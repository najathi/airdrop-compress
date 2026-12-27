//! Shares new results and the conversion settings between a person's own devices, directly over
//! their network. There is no server and no account: two devices are paired once, by comparing a
//! number on both screens, and from then on recognise each other by their keys.
//!
//! Nothing listens on the network until the person adds the first device.

mod channel;
#[cfg(not(target_os = "ios"))]
mod discovery;
mod session;
mod store;

use std::collections::HashMap;
use std::fs::{self, File, TryLockError};
use std::io;
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use dropfold_core::history::fingerprint;
use dropfold_core::naming::{is_risky, received_name};
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use store::{Peer, Store, Waiting};

/// The service that devices look for on the network.
pub const SERVICE: &str = "_dropfold._tcp";
/// Used if it is free, so a device can be reached by its address alone.
pub const PORT: u16 = 47653;

const PAIRING_TIME: Duration = Duration::from_secs(300);
/// How often a device that is around is asked for news it couldn't deliver itself.
const LOOK_AGAIN: Duration = Duration::from_secs(120);
const FIRST_RETRY: Duration = Duration::from_secs(5);
const LAST_RETRY: Duration = Duration::from_secs(300);
const CONNECT_TIME: Duration = Duration::from_secs(3);
const MOST_CONNECTIONS: usize = 16;

/// The app around this crate. Called from any thread, never while a lock is held.
pub trait Host: Send + Sync {
    /// Something shown to the user changed.
    fn changed(&self);
    /// Saves a complete file that another device made, under a name nobody uses, and returns that
    /// name. The file may be moved; what is left of it is deleted.
    fn receive(&self, file: &Path, name: &str, from: &str) -> io::Result<String>;
    /// Whether a result that was here once still is.
    fn still_has(&self, name: &str) -> bool;
    /// Another device changed these conversion settings.
    fn settings(&self, values: &Map<String, Value>);
    /// A device sent this many files, and no more follow for now.
    fn finished(&self, from: &str, files: usize);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Network,
    /// For tests: other devices can't connect, and no firewall asks about it.
    ThisComputer,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Status {
    /// Goes up with every change.
    pub revision: u64,
    pub name: String,
    pub pairing: Pairing,
    /// Devices nearby that can be paired now.
    pub nearby: Vec<Nearby>,
    pub devices: Vec<Device>,
    pub share_files: bool,
    pub share_settings: bool,
    /// The result of the last pairing, or what doesn't work.
    pub notice: Option<String>,
    /// What to announce on the network, for systems where the app has to do it.
    pub advert: Option<Advert>,
    /// Where this device can be reached.
    pub address: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum Pairing {
    #[default]
    Closed,
    Open,
    Calling,
    /// The person has to compare the code with the one on the other device.
    Asking {
        name: String,
        code: String,
        answered: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Nearby {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Presence {
    Syncing,
    Nearby,
    Away,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Device {
    pub key: String,
    pub name: String,
    pub presence: Presence,
    /// Files still to be sent to it.
    pub waiting: usize,
    /// When it was last in sync, in seconds since 1970.
    pub synced: Option<f64>,
    pub problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Advert {
    pub id: String,
    pub port: u16,
    /// Only while pairing, so the network doesn't learn it otherwise.
    pub name: Option<String>,
}

/// What is going on with one paired device.
#[derive(Default)]
struct Link {
    addresses: Vec<SocketAddr>,
    /// It announces itself, or was reached just now.
    present: bool,
    busy: bool,
    next: Option<Instant>,
    failures: u32,
    problem: Option<String>,
}

#[derive(Default)]
enum Step {
    #[default]
    Closed,
    Open {
        until: Instant,
    },
    Calling {
        attempt: u64,
    },
    Asking {
        attempt: u64,
        name: String,
        code: String,
        answer: Option<bool>,
    },
}

struct Network {
    port: u16,
    listening: Option<thread::JoinHandle<()>>,
    #[cfg(not(target_os = "ios"))]
    discovery: Option<discovery::Discovery>,
}

#[derive(Default)]
struct State {
    revision: u64,
    active: bool,
    /// Changes when the network is turned on or off; threads of an earlier one end.
    generation: u64,
    network: Option<Network>,
    links: HashMap<String, Link>,
    nearby: HashMap<String, (String, Vec<SocketAddr>)>,
    step: Step,
    attempts: u64,
    notice: Option<String>,
    connections: HashMap<u64, TcpStream>,
}

pub struct Devices {
    folder: PathBuf,
    name: String,
    key: Vec<u8>,
    public: String,
    store: Store,
    host: Box<dyn Host>,
    reach: Reach,
    state: Mutex<State>,
    /// Signals every change of the state.
    news: Condvar,
    /// Held while the network is turned on or off.
    switching: Mutex<()>,
    this: Weak<Self>,
    /// Only one copy of the app can speak for this device.
    _lock: File,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let byte = |i| text.get(i..i + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok());
    text.len().is_multiple_of(2).then(|| (0..text.len()).step_by(2).map(byte).collect()).flatten()
}

/// Names a device on the network without giving its key away.
fn short_id(public: &str) -> String {
    hex(&Sha256::digest(public.as_bytes())[..8])
}

fn clean_name(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
    let name = name.trim();
    if name.is_empty() { "Unnamed device".into() } else { name.into() }
}

/// This device's address on its network. Sends nothing: it only asks which way packets would go.
fn own_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()? {
        SocketAddr::V4(address) if !address.ip().is_loopback() => Some(*address.ip()),
        _ => None,
    }
}

impl Devices {
    /// `None` if another copy of the app uses this folder.
    pub fn open(folder: &Path, name: &str, reach: Reach, host: Box<dyn Host>) -> io::Result<Option<Arc<Self>>> {
        fs::create_dir_all(folder)?;
        let lock = File::options().write(true).create(true).truncate(false).open(folder.join("sync.lock"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(e)) => return Err(e),
        }
        let store = Store::open(folder)?;
        let saved = unhex(&store.data().key).filter(|k| k.len() == 32);
        let key = match saved {
            Some(key) => key,
            None => {
                let key = channel::new_key()?;
                store.update(|data| {
                    // Without its key this device is a new one to all others.
                    data.peers.clear();
                    data.outbox.clear();
                    data.key = hex(&key);
                })?;
                key
            }
        };
        let public = hex(&channel::public_key(&key)?);
        let incoming = folder.join("incoming");
        // Left by an app that was stopped while receiving; the lock proves none is in use.
        let _ = fs::remove_dir_all(&incoming);
        fs::create_dir_all(&incoming)?;
        Ok(Some(Arc::new_cyclic(|this| Self {
            folder: folder.to_owned(),
            name: clean_name(name),
            key,
            public,
            store,
            host,
            reach,
            state: Mutex::default(),
            news: Condvar::new(),
            switching: Mutex::new(()),
            this: this.clone(),
            _lock: lock,
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes the state, then tells everyone who waits for or shows it.
    fn change<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let result = {
            let mut state = self.state();
            state.revision += 1;
            change(&mut state)
        };
        self.news.notify_all();
        self.host.changed();
        result
    }

    fn save<T>(&self, change: impl FnOnce(&mut store::Data) -> T) -> io::Result<T> {
        self.store.update(change).inspect_err(|e| log::error!("Couldn't save the list of devices: {e}"))
    }

    pub fn status(&self) -> Status {
        let state = self.state();
        let data = self.store.data();
        let device = |peer: &Peer| {
            let link = state.links.get(&peer.key);
            let presence = match link {
                Some(link) if link.busy => Presence::Syncing,
                Some(link) if link.present => Presence::Nearby,
                _ => Presence::Away,
            };
            Device {
                key: peer.key.clone(),
                name: peer.name.clone(),
                presence,
                waiting: data.waiting_for(&peer.key),
                synced: peer.synced,
                problem: link.and_then(|l| l.problem.clone()),
            }
        };
        let pairing = match &state.step {
            Step::Closed => Pairing::Closed,
            Step::Open { .. } => Pairing::Open,
            Step::Calling { .. } => Pairing::Calling,
            Step::Asking { name, code, answer, .. } => {
                Pairing::Asking { name: name.clone(), code: code.clone(), answered: answer.is_some() }
            }
        };
        let mut nearby: Vec<_> =
            state.nearby.iter().map(|(id, (name, _))| Nearby { id: id.clone(), name: name.clone() }).collect();
        nearby.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        let port = state.network.as_ref().map(|n| n.port);
        // Only needed for pairing, so the network isn't asked otherwise.
        let address = port.filter(|_| pairing != Pairing::Closed).and_then(|port| {
            let ip = own_address()?;
            Some(if port == PORT { ip.to_string() } else { format!("{ip}:{port}") })
        });
        Status {
            revision: state.revision,
            name: self.name.clone(),
            nearby: if pairing == Pairing::Open { nearby } else { Vec::new() },
            devices: data.peers.iter().map(device).collect(),
            share_files: data.share_files,
            share_settings: data.share_settings,
            notice: state.notice.clone(),
            advert: port.map(|port| self.advert(&state, port)),
            address,
            pairing,
        }
    }

    /// Waits until something changes after this revision, at most for `time`.
    pub fn wait(&self, revision: u64, time: Duration) -> Status {
        let same = |state: &mut State| state.revision == revision;
        drop(self.news.wait_timeout_while(self.state(), time, same).unwrap_or_else(PoisonError::into_inner));
        self.status()
    }

    // Turning it on and off -------------------------------------------------

    /// Connects to the paired devices, if there are any.
    pub fn start(&self) {
        if self.state().active {
            return;
        }
        self.change(|state| state.active = true);
        self.switch_network();
    }

    /// Leaves the network. Transfers in progress are repeated next time.
    pub fn stop(&self) {
        self.change(|state| {
            state.active = false;
            state.step = Step::Closed;
        });
        self.switch_network();
    }

    fn advert(&self, state: &State, port: u16) -> Advert {
        let pairing = !matches!(state.step, Step::Closed);
        Advert { id: short_id(&self.public), port, name: pairing.then(|| self.name.clone()) }
    }

    /// Joins or leaves the network, and updates what this device says about itself there.
    fn switch_network(&self) {
        let _one_at_a_time = self.switching.lock().unwrap_or_else(PoisonError::into_inner);
        let (wanted, port) = {
            let state = self.state();
            let needed = !self.store.data().peers.is_empty() || !matches!(state.step, Step::Closed);
            (state.active && needed, state.network.as_ref().map(|n| n.port))
        };
        match (wanted, port) {
            (true, None) => {
                if let Err(e) = self.join() {
                    log::error!("Couldn't use the network: {e}");
                    self.change(|state| {
                        state.step = Step::Closed;
                        state.notice = Some(format!("Couldn't use the network: {e}"));
                    });
                }
            }
            (false, Some(port)) => self.leave(port),
            _ => {}
        }
        #[cfg(not(target_os = "ios"))]
        {
            let state = self.state();
            if let Some(Network { port, discovery: Some(discovery), .. }) = &state.network
                && let Err(e) = discovery.advertise(&self.advert(&state, *port))
            {
                log::warn!("Couldn't announce this device: {e}");
            }
        }
    }

    fn join(&self) -> io::Result<()> {
        let listener = match self.reach {
            Reach::Network => TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT))
                .or_else(|_| TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)))?,
            Reach::ThisComputer => TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?,
        };
        let port = listener.local_addr()?.port();
        #[cfg(not(target_os = "ios"))]
        let discovery = (self.reach == Reach::Network).then(|| discovery::Discovery::start(self.this.clone()));
        #[cfg(not(target_os = "ios"))]
        let discovery = discovery.and_then(|started| {
            started.inspect_err(|e| log::warn!("Devices can't be found automatically: {e}")).ok()
        });
        let network = Network {
            port,
            listening: None,
            #[cfg(not(target_os = "ios"))]
            discovery,
        };
        let peers = self.store.data().peers.clone();
        let generation = self.change(|state| {
            state.network = Some(network);
            state.generation += 1;
            state.links.clear();
            for peer in peers {
                // Its last address may still be right, and works where discovery is blocked.
                let next = (!peer.address.is_empty()).then(Instant::now);
                state.links.insert(peer.key, Link { next, ..Link::default() });
            }
            state.generation
        });
        if let Some(devices) = self.this.upgrade() {
            let listening = thread::spawn(move || devices.listen(&listener, generation));
            if let Some(network) = &mut self.state().network {
                network.listening = Some(listening);
            }
        }
        if let Some(devices) = self.this.upgrade() {
            thread::spawn(move || devices.keep_in_touch(generation));
        }
        log::info!("Sharing with other devices on port {port}");
        Ok(())
    }

    fn leave(&self, port: u16) {
        let network = self.change(|state| {
            state.generation += 1;
            for stream in state.connections.values() {
                let _ = stream.shutdown(Shutdown::Both);
            }
            state.connections.clear();
            state.links.clear();
            state.nearby.clear();
            state.network.take()
        });
        // Wakes the listener, so it sees that it is over. The port has to be free again after this.
        let awake = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), CONNECT_TIME).is_ok();
        // Ends discovery, which mustn't happen while the state is locked: it may be reporting.
        if let Some(listening) = network.and_then(|n| n.listening)
            && awake
        {
            let _ = listening.join();
        }
        log::info!("No longer sharing with other devices");
    }

    fn listen(self: Arc<Self>, listener: &TcpListener, generation: u64) {
        for stream in listener.incoming() {
            if self.state().generation != generation {
                return;
            }
            let Ok(stream) = stream else {
                // For example too many open files; don't spin.
                thread::sleep(Duration::from_millis(200));
                continue;
            };
            let devices = self.clone();
            thread::spawn(move || {
                let Some(id) = devices.register(&stream, generation) else { return };
                if let Err(e) = devices.answer(stream) {
                    log::debug!("A device that connected here: {e}");
                }
                devices.state().connections.remove(&id);
            });
        }
    }

    /// Remembers a connection, so it can be cut when the network is turned off. `None` if there
    /// are too many already.
    fn register(&self, stream: &TcpStream, generation: u64) -> Option<u64> {
        let copy = stream.try_clone().ok()?;
        let mut state = self.state();
        if state.generation != generation || state.connections.len() >= MOST_CONNECTIONS {
            return None;
        }
        state.attempts += 1;
        let id = state.attempts;
        state.connections.insert(id, copy);
        Some(id)
    }

    // Keeping in touch ------------------------------------------------------

    /// Calls the paired devices when there is something to say.
    fn keep_in_touch(self: Arc<Self>, generation: u64) {
        loop {
            let mut due = Vec::new();
            let mut expired = false;
            {
                let mut state = self.state();
                if state.generation != generation {
                    return;
                }
                let now = Instant::now();
                let mut wake = now + Duration::from_secs(3600);
                match state.step {
                    Step::Open { until } if until <= now => expired = true,
                    Step::Open { until } => wake = until,
                    _ => {}
                }
                for (key, link) in state.links.iter_mut().filter(|(_, l)| !l.busy) {
                    match link.next {
                        Some(time) if time <= now => {
                            (link.busy, link.next) = (true, None);
                            due.push(key.clone());
                        }
                        Some(time) => wake = wake.min(time),
                        None => {}
                    }
                }
                if due.is_empty() && !expired {
                    let time = wake.saturating_duration_since(now);
                    drop(self.news.wait_timeout(state, time).unwrap_or_else(PoisonError::into_inner));
                    continue;
                }
            }
            if expired {
                self.close_pairing();
            }
            for key in due {
                let devices = self.clone();
                thread::spawn(move || {
                    let result = devices.call(&key, generation);
                    devices.release(&key, result.as_ref().err());
                });
            }
        }
    }

    /// Reserves a device for one connection at a time.
    fn reserve(&self, key: &str) -> bool {
        self.change(|state| {
            let link = state.links.entry(key.to_owned()).or_default();
            !std::mem::replace(&mut link.busy, true)
        })
    }

    /// Ends a connection with a device, and decides when to call it again.
    fn release(&self, key: &str, error: Option<&io::Error>) {
        let waiting = self.store.data().waiting_for(key) > 0;
        if let Some(e) = error {
            // Devices are away most of the time.
            let level = if e.kind() == io::ErrorKind::NotConnected { log::Level::Debug } else { log::Level::Info };
            log::log!(level, "Couldn't sync: {e}");
        }
        self.change(|state| {
            let Some(link) = state.links.get_mut(key) else { return };
            link.busy = false;
            let retry = FIRST_RETRY.saturating_mul(1 << link.failures.min(6)).min(LAST_RETRY);
            let now = Instant::now();
            match error {
                None => {
                    (link.present, link.failures, link.problem) = (true, 0, None);
                    // Something may have been added while the connection was ending.
                    let again = link.next.is_some_and(|time| time <= now);
                    link.next = Some(if again { now } else { now + LOOK_AGAIN });
                }
                Some(e) if e.kind() == io::ErrorKind::ResourceBusy => {
                    // Both called at once. Only one of them tries again soon, so it gets through.
                    let wait = if self.public.as_str() < key { 50 } else { 1000 };
                    link.next = Some(now + Duration::from_millis(wait));
                }
                Some(e) => {
                    link.failures += 1;
                    let gone = matches!(
                        e.kind(),
                        io::ErrorKind::NotConnected
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::ConnectionRefused
                            | io::ErrorKind::HostUnreachable
                            | io::ErrorKind::NetworkUnreachable
                    );
                    // Away is normal, not a problem to report.
                    link.problem = (!gone).then(|| e.to_string());
                    link.present &= !gone;
                    link.next = (waiting || link.present).then(|| now + retry);
                }
            }
        });
    }

    /// Calls every paired device soon, because there is something new.
    fn tell_all(&self) {
        self.change(|state| {
            for link in state.links.values_mut() {
                (link.next, link.failures) = (Some(Instant::now()), 0);
            }
        });
    }

    /// A device announced itself. `name` is given only while it is ready to be paired.
    pub fn found(&self, id: &str, name: Option<&str>, addresses: Vec<SocketAddr>) {
        if id == short_id(&self.public) || addresses.is_empty() {
            return;
        }
        let peer = self.store.data().peers.iter().find(|p| short_id(&p.key) == id).map(|p| p.key.clone());
        self.change(|state| {
            if state.network.is_none() {
                return;
            }
            match name {
                Some(name) => drop(state.nearby.insert(id.to_owned(), (clean_name(name), addresses.clone()))),
                None => drop(state.nearby.remove(id)),
            }
            if let Some(key) = peer {
                let link = state.links.entry(key).or_default();
                // Announcements are repeated; only news is a reason to call.
                if !link.present || link.addresses != addresses {
                    (link.next, link.failures) = (Some(Instant::now()), 0);
                }
                (link.addresses, link.present) = (addresses, true);
            }
        });
    }

    /// A device left the network.
    pub fn lost(&self, id: &str) {
        let peer = self.store.data().peers.iter().find(|p| short_id(&p.key) == id).map(|p| p.key.clone());
        self.change(|state| {
            state.nearby.remove(id);
            if let Some(link) = peer.and_then(|key| state.links.get_mut(&key)) {
                (link.present, link.addresses) = (false, Vec::new());
            }
        });
    }

    // Pairing ---------------------------------------------------------------

    /// Lets other devices find this one and ask to be paired, for a few minutes.
    pub fn open_pairing(&self) {
        self.change(|state| {
            state.notice = None;
            if matches!(state.step, Step::Closed | Step::Open { .. }) {
                state.step = Step::Open { until: Instant::now() + PAIRING_TIME };
            }
        });
        self.switch_network();
    }

    /// Stops looking for devices, or says no to one that asks.
    pub fn close_pairing(&self) {
        self.change(|state| (state.step, state.notice) = (Step::Closed, None));
        self.switch_network();
    }

    /// Pairs with a device from the list of those nearby.
    pub fn pair(&self, id: &str) {
        let addresses = self.state().nearby.get(id).map(|(_, addresses)| addresses.clone());
        self.call_to_pair(addresses.unwrap_or_default());
    }

    /// Pairs with a device by its address, such as `192.168.1.20`, where discovery is blocked.
    pub fn pair_address(&self, address: &str) -> Result<(), String> {
        let address = address.trim();
        let parsed = address.parse().or_else(|_| address.parse().map(|ip| SocketAddr::new(ip, PORT)));
        let address = parsed.map_err(|_| "Enter an address such as 192.168.1.20".to_owned())?;
        self.open_pairing();
        self.call_to_pair(vec![address]);
        Ok(())
    }

    fn call_to_pair(&self, addresses: Vec<SocketAddr>) {
        let Some(devices) = self.this.upgrade() else { return };
        let attempt = self.change(|state| {
            if !matches!(state.step, Step::Open { .. }) || state.network.is_none() {
                return None;
            }
            state.notice = None;
            state.attempts += 1;
            state.step = Step::Calling { attempt: state.attempts };
            Some((state.attempts, state.generation))
        });
        let Some((attempt, generation)) = attempt else { return };
        thread::spawn(move || {
            let result = devices.connect(&addresses, None, generation).and_then(|(channel, address, id)| {
                let result = devices.call_new(channel, address, attempt);
                devices.state().connections.remove(&id);
                result
            });
            devices.end_attempt(attempt, result);
        });
    }

    /// The person compared the codes.
    pub fn answer_pairing(&self, same: bool) {
        self.change(|state| {
            if let Step::Asking { answer, .. } = &mut state.step {
                *answer = answer.or(Some(same));
            }
        });
    }

    /// Shows how an attempt ended, unless another one has replaced it.
    fn end_attempt(&self, attempt: u64, result: io::Result<String>) {
        let current = self.change(|state| {
            let current = matches!(&state.step,
                Step::Calling { attempt: a } | Step::Asking { attempt: a, .. } if *a == attempt);
            if current {
                (state.step, state.notice) = match &result {
                    Ok(name) => (Step::Closed, Some(format!("Paired with {name}"))),
                    Err(e) => (Step::Open { until: Instant::now() + PAIRING_TIME }, Some(e.to_string())),
                };
            }
            current
        });
        if current {
            self.switch_network();
        }
    }

    /// Forgets a device. It can't connect here again, and nothing more is sent to it.
    pub fn remove(&self, key: &str) -> io::Result<()> {
        self.save(|data| {
            data.peers.retain(|p| p.key != key);
            data.outbox.iter_mut().for_each(|w| w.to.retain(|k| k != key));
        })?;
        self.change(|state| {
            state.links.remove(key);
            // Also ends a transfer in progress. The other devices connect again by themselves.
            for stream in state.connections.values() {
                let _ = stream.shutdown(Shutdown::Both);
            }
        });
        self.switch_network();
        Ok(())
    }

    // Sharing ---------------------------------------------------------------

    pub fn has_devices(&self) -> bool {
        !self.store.data().peers.is_empty()
    }

    pub fn set_sharing(&self, files: bool, settings: bool) -> io::Result<()> {
        self.save(|data| {
            (data.share_files, data.share_settings) = (files, settings);
            if !files {
                data.outbox.clear();
            }
        })?;
        self.tell_all();
        Ok(())
    }

    /// Sends new results to every paired device, now or once it is around. With `copy`, the file
    /// is copied first because the app can't promise to keep it where it is.
    pub fn share(&self, file: &Path, name: &str, copy: bool) -> io::Result<()> {
        let extension = Path::new(name).extension().unwrap_or_default().to_string_lossy().into_owned();
        {
            let data = self.store.data();
            if data.peers.is_empty() || !data.share_files || is_risky(&extension) {
                return Ok(());
            }
        }
        let sha256 = fingerprint(file)?;
        let id = {
            let mut state = self.state();
            state.attempts += 1;
            // Ids mustn't repeat after a restart.
            ((store::now() * 1000.0) as u64) << 16 | (state.attempts & 0xffff)
        };
        let path = if copy {
            let path = Path::new(&id.to_string()).join(received_name(name).unwrap_or_else(|| "file".into()));
            let target = self.store.outbox().join(&path);
            fs::create_dir_all(self.store.outbox().join(id.to_string()))?;
            fs::copy(file, &target)?;
            path
        } else {
            file.to_owned()
        };
        self.save(|data| {
            data.remember(sha256, name.to_owned());
            let to = data.peers.iter().map(|p| p.key.clone()).collect();
            data.outbox.push(Waiting { id, path, name: name.to_owned(), added: store::now(), to });
        })?;
        self.tell_all();
        Ok(())
    }

    /// The person changed the conversion settings here. Values another device may know about but
    /// this one doesn't are kept.
    pub fn set_settings(&self, values: &Map<String, Value>) -> io::Result<()> {
        let new = session::merged(&self.store.data().settings.values, values);
        if new == self.store.data().settings.values {
            return Ok(());
        }
        self.save(|data| {
            // Later than any change seen so far, even if another device's clock is ahead.
            let now = (store::now() * 1000.0) as u64;
            data.settings = store::Shared { at: now.max(data.settings.at.saturating_add(1)), values: new };
        })?;
        if self.store.data().share_settings {
            self.tell_all();
        }
        Ok(())
    }

    /// The settings as they were before this version began to track changes; ignored once it does.
    /// They lose against any that were changed later. `at` is when they were last changed, if they ever were.
    pub fn introduce_settings(&self, values: &Map<String, Value>, at: u64) -> io::Result<()> {
        if !self.store.data().settings.values.is_empty() {
            return Ok(());
        }
        self.save(|data| data.settings = store::Shared { at, values: values.clone() })
    }
}
