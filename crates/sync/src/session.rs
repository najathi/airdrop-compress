//! What two devices do once they are connected: pair, or bring each other up to date.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use dropfold_core::history::fingerprint;
use dropfold_core::naming::{is_risky, received_name};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::channel::{CHUNK, Channel, Hello, Message, Refusal};
use crate::store::{Peer, Waiting, now};
use crate::{CONNECT_TIME, Devices, Step, clean_name, hex, own_address};

/// How long a person may take to compare the codes.
const COMPARING: Duration = Duration::from_secs(120);
/// Checking and saving a large file takes the other device a while.
const SAVING: Duration = Duration::from_secs(120);
const LARGEST_FILE: u64 = 4 << 30;

fn failed(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

fn unexpected(message: &Message) -> io::Error {
    log::debug!("Unexpected: {message:?}");
    failed("The other device runs a version that doesn't fit. Update Dropfold on both.")
}

/// Puts the values of a patch such as `{"images": {"format": "avif"}}` over others.
pub fn merged(old: &Map<String, Value>, patch: &Map<String, Value>) -> Map<String, Value> {
    let mut all = old.clone();
    for (key, value) in patch {
        let value = match (old.get(key), value) {
            (Some(Value::Object(old)), Value::Object(new)) => merged(old, new).into(),
            _ => value.clone(),
        };
        all.insert(key.clone(), value);
    }
    all
}

/// Six digits that two devices show only if nobody sits between them. Whoever tries has one
/// guess: each side is bound to its number before it learns the other's.
fn code(binding: &[u8], caller: &str, answerer: &str) -> String {
    let mut hash = Sha256::new();
    for part in [b"dropfold pairing", binding, caller.as_bytes(), answerer.as_bytes()] {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part);
    }
    let hash = hash.finalize();
    let number = hash[..8].iter().fold(0u64, |n, b| n << 8 | u64::from(*b)) % 1_000_000;
    format!("{:03} {:03}", number / 1000, number % 1000)
}

fn random() -> io::Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|e| failed(e.to_string()))?;
    Ok(hex(&bytes))
}

impl Devices {
    fn hello(&self, pairing: bool) -> Hello {
        let port = self.state().network.as_ref().map_or(0, |n| n.port);
        let data = self.store.data();
        let settings = (!pairing && data.share_settings).then(|| data.settings.clone());
        Hello { pairing, name: self.name.clone(), port, settings }
    }

    /// Tries a device's addresses, first those in this device's own part of the network, until
    /// one answers and, if a key is given, proves to be that device. Nothing is said to others.
    pub(crate) fn connect(
        &self,
        addresses: &[SocketAddr],
        key: Option<&str>,
        generation: u64,
    ) -> io::Result<(Channel, SocketAddr, u64)> {
        let mut addresses = addresses.to_vec();
        let near = own_address().map(|ip| ip.octets());
        addresses.sort_by_key(|address| match (address, near) {
            (SocketAddr::V4(a), Some(near)) => a.ip().octets()[..3] != near[..3],
            _ => true,
        });
        let away = || io::Error::new(io::ErrorKind::NotConnected, "The device isn't on this network now");
        let mut last = away();
        for address in addresses {
            let stream = match TcpStream::connect_timeout(&address, CONNECT_TIME) {
                Ok(stream) => stream,
                Err(e) => {
                    last = io::Error::new(e.kind(), format!("Couldn't reach {address}: {e}"));
                    continue;
                }
            };
            let id = self.register(&stream, generation).ok_or(io::ErrorKind::ConnectionAborted)?;
            match Channel::call(stream, &self.key) {
                Ok(channel) if key.is_none_or(|key| hex(&channel.remote) == key) => {
                    return Ok((channel, address, id));
                }
                // Another device has this address now.
                Ok(_) => last = away(),
                // Firewalls often accept a connection and then hold it.
                Err(e) => {
                    let message =
                        format!("{address} doesn't answer. A firewall may be blocking Dropfold there ({e})");
                    last = io::Error::new(io::ErrorKind::TimedOut, message);
                }
            }
            self.state().connections.remove(&id);
        }
        Err(last)
    }

    /// Calls a paired device and brings both up to date.
    pub(crate) fn call(&self, key: &str, generation: u64) -> io::Result<()> {
        let mut addresses = self.state().links.get(key).map(|l| l.addresses.clone()).unwrap_or_default();
        let saved = self.store.data().peer(key).and_then(|p| p.address.parse().ok());
        addresses.extend(saved.filter(|a| !addresses.contains(a)));
        let (channel, _, id) = self.connect(&addresses, Some(key), generation)?;
        let result = self.call_paired(channel, key);
        self.state().connections.remove(&id);
        result
    }

    fn call_paired(&self, mut channel: Channel, key: &str) -> io::Result<()> {
        let mine = self.hello(false);
        channel.send(&Message::Hello(mine))?;
        let theirs = match channel.receive()? {
            Message::Hello(hello) => hello,
            Message::Refused { why: Refusal::Busy } => {
                return Err(io::Error::new(io::ErrorKind::ResourceBusy, "The device is busy"));
            }
            Message::Refused { .. } => {
                return Err(failed("It was removed on the other device. Remove it here too, then pair again."));
            }
            other => return Err(unexpected(&other)),
        };
        self.exchange(&mut channel, key, theirs, true)
    }

    /// Handles a device that connected here.
    pub(crate) fn answer(&self, stream: TcpStream) -> io::Result<()> {
        let ip = stream.peer_addr()?.ip();
        let mut channel = Channel::answer(stream, &self.key)?;
        let key = hex(&channel.remote);
        let Message::Hello(hello) = channel.receive()? else { return Err(failed("no greeting")) };
        let address = SocketAddr::new(ip, hello.port);
        if hello.pairing {
            return self.answer_new(&mut channel, &hello, &key, address);
        }
        if self.store.data().peer(&key).is_none() {
            return channel.send(&Message::Refused { why: Refusal::NotPaired });
        }
        if !self.reserve(&key) {
            return channel.send(&Message::Refused { why: Refusal::Busy });
        }
        let result = channel.send(&Message::Hello(self.hello(false))).and_then(|()| {
            if hello.port != 0 {
                self.save(|data| {
                    if let Some(peer) = data.peers.iter_mut().find(|p| p.key == key) {
                        peer.address = address.to_string();
                    }
                })?;
            }
            self.exchange(&mut channel, &key, hello, false)
        });
        self.release(&key, result.as_ref().err());
        result
    }

    // Bringing each other up to date ----------------------------------------

    fn exchange(&self, channel: &mut Channel, key: &str, theirs: Hello, first: bool) -> io::Result<()> {
        let name = clean_name(&theirs.name);
        if let Some(settings) = theirs.settings {
            self.take_settings(settings, &name)?;
        }
        if first {
            self.send_files(channel, key)?;
            self.receive_files(channel, &name)?;
        } else {
            self.receive_files(channel, &name)?;
            self.send_files(channel, key)?;
        }
        self.save(|data| {
            if let Some(peer) = data.peers.iter_mut().find(|p| p.key == key) {
                (peer.name, peer.synced) = (name, Some(now()));
            }
        })
    }

    fn take_settings(&self, theirs: crate::store::Shared, name: &str) -> io::Result<()> {
        let mine = self.store.data().settings.clone();
        // Both sides do the same sum, so both end up with the same: the newer values, and those
        // that only the older settings have.
        let (old, new) = if theirs.is_newer_than(&mine) { (&mine, &theirs) } else { (&theirs, &mine) };
        let values = merged(&old.values, &new.values);
        if !self.store.data().share_settings || (new.at == mine.at && values == mine.values) {
            return Ok(());
        }
        let changed = values != mine.values;
        let settled = crate::store::Shared { at: new.at, values: values.clone() };
        let replaced = self.save(|data| {
            // If the person changed something just now, the next connection sorts it out.
            let same = data.settings == mine;
            if same {
                data.settings = settled;
            }
            same
        })?;
        if !changed || !replaced {
            return Ok(());
        }
        log::info!("Took over the conversion settings from {name}");
        self.host.settings(&values);
        Ok(())
    }

    fn send_files(&self, channel: &mut Channel, key: &str) -> io::Result<()> {
        let mut tried = Vec::new();
        loop {
            let next = {
                let data = self.store.data();
                let mine = |w: &&Waiting| w.to.iter().any(|k| k == key) && !tried.contains(&w.id);
                data.outbox.iter().find(mine).cloned()
            };
            let Some(waiting) = next else { break };
            tried.push(waiting.id);
            if self.send_file(channel, &waiting)? {
                self.save(|data| {
                    if let Some(w) = data.outbox.iter_mut().find(|w| w.id == waiting.id) {
                        w.to.retain(|k| k != key);
                    }
                })?;
                self.change(|_| ());
            }
        }
        channel.send(&Message::Done)
    }

    /// Returns whether the file needn't be offered again.
    fn send_file(&self, channel: &mut Channel, waiting: &Waiting) -> io::Result<bool> {
        let path = self.store.file(waiting);
        let prepared = fingerprint(&path).and_then(|sha256| {
            let file = File::open(&path)?;
            Ok((sha256, file.metadata()?.len(), file))
        });
        let (sha256, size, mut file) = match prepared {
            Ok(prepared) => prepared,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                log::info!("{} is gone, so it isn't sent", waiting.name);
                return Ok(true);
            }
            Err(e) => {
                log::warn!("Couldn't read {}: {e}", waiting.name);
                return Ok(false);
            }
        };
        channel.send(&Message::Offer { name: waiting.name.clone(), size, sha256 })?;
        match channel.receive()? {
            Message::Want => {}
            Message::Enough => return Ok(true),
            other => return Err(unexpected(&other)),
        }
        let mut left = size;
        let mut buffer = vec![0; CHUNK];
        while left > 0 {
            let part = &mut buffer[..usize::try_from(left).unwrap_or(CHUNK).min(CHUNK)];
            file.read_exact(part)?;
            channel.send_data(part)?;
            left -= part.len() as u64;
        }
        channel.patience(Some(SAVING))?;
        let answer = channel.receive()?;
        channel.patience(None)?;
        match answer {
            Message::Saved => Ok(true),
            Message::Failed => Ok(false),
            other => Err(unexpected(&other)),
        }
    }

    fn receive_files(&self, channel: &mut Channel, from: &str) -> io::Result<()> {
        let mut count = 0;
        let result = loop {
            // The other device first reads the whole file to describe it.
            channel.patience(Some(SAVING))?;
            let message = channel.receive();
            channel.patience(None)?;
            match message {
                Ok(Message::Offer { name, size, sha256 }) => {
                    match self.receive_file(channel, &name, size, &sha256, from) {
                        Ok(saved) => count += usize::from(saved),
                        Err(e) => break Err(e),
                    }
                }
                Ok(Message::Done) => break Ok(()),
                Ok(other) => break Err(unexpected(&other)),
                Err(e) => break Err(e),
            }
        };
        if count > 0 {
            self.host.finished(from, count);
        }
        result
    }

    /// Returns whether the file is new here.
    fn receive_file(
        &self,
        channel: &mut Channel,
        name: &str,
        size: u64,
        sha256: &str,
        from: &str,
    ) -> io::Result<bool> {
        let known = {
            let data = self.store.data();
            data.known.iter().find(|k| k.sha256 == sha256).map(|k| k.name.clone())
        };
        let have = known.is_some_and(|name| self.host.still_has(&name));
        let safe = received_name(name).filter(|n| !n.rsplit('.').next().is_some_and(is_risky));
        let wanted = !have && size <= LARGEST_FILE && self.store.data().share_files;
        let Some(name) = safe.filter(|_| wanted) else {
            channel.send(&Message::Enough)?;
            return Ok(false);
        };
        channel.send(&Message::Want)?;

        let path = self.folder.join("incoming").join(format!("{}.part", random()?));
        // A file that couldn't be written doesn't end the connection: all of it was read.
        let result = download(channel, &path, size, sha256)
            .map(|written| written.and_then(|()| self.host.receive(&path, &name, from)));
        let _ = fs::remove_file(&path);
        match result? {
            Ok(saved) => {
                // It is here for good, so say so even if remembering it fails.
                let _ = self.save(|data| data.remember(sha256.to_owned(), saved));
                channel.send(&Message::Saved)?;
                Ok(true)
            }
            Err(e) => {
                log::error!("Couldn't save {name} from {from}: {e}");
                channel.send(&Message::Failed)?;
                Ok(false)
            }
        }
    }

    // Pairing ---------------------------------------------------------------

    /// Pairing, on the side where the person chose the other device. Returns its name.
    pub(crate) fn call_new(&self, mut channel: Channel, address: SocketAddr, attempt: u64) -> io::Result<String> {
        let key = hex(&channel.remote);
        if key == self.public {
            return Err(failed("That is this device"));
        }
        channel.send(&Message::Hello(self.hello(true)))?;
        let theirs = match channel.receive()? {
            Message::Hello(hello) => hello,
            Message::Refused { why: Refusal::Busy } => return Err(failed("The other device is busy. Try again.")),
            Message::Refused { .. } => return Err(failed("Choose “Add a device” on the other device first")),
            other => return Err(unexpected(&other)),
        };
        let Message::Commit { sha256 } = channel.receive()? else { return Err(failed("Pairing failed. Try again.")) };
        let mine = random()?;
        channel.send(&Message::Number { value: mine.clone() })?;
        let Message::Number { value } = channel.receive()? else { return Err(failed("Pairing failed. Try again.")) };
        if hex(&Sha256::digest(value.as_bytes())) != sha256 {
            return Err(failed("Pairing failed. Try again."));
        }
        let code = code(&channel.binding, &mine, &value);
        self.compare(&mut channel, attempt, &theirs, code, &key, SocketAddr::new(address.ip(), theirs.port))
    }

    /// Pairing, on the side that was asked.
    fn answer_new(&self, channel: &mut Channel, hello: &Hello, key: &str, address: SocketAddr) -> io::Result<()> {
        let attempt = self.change(|state| {
            let free = match state.step {
                Step::Open { .. } => Ok(()),
                // Both people chose the other device at once: the one with the lower key calls.
                Step::Calling { .. } if key < self.public.as_str() => Ok(()),
                Step::Closed => Err(Refusal::NotPairing),
                _ => Err(Refusal::Busy),
            };
            free.map(|()| {
                state.notice = None;
                state.attempts += 1;
                state.step = Step::Calling { attempt: state.attempts };
                state.attempts
            })
        });
        let attempt = match attempt {
            Ok(attempt) => attempt,
            Err(why) => return channel.send(&Message::Refused { why }),
        };
        let mut run = || {
            channel.send(&Message::Hello(self.hello(true)))?;
            let mine = random()?;
            channel.send(&Message::Commit { sha256: hex(&Sha256::digest(mine.as_bytes())) })?;
            let Message::Number { value } = channel.receive()? else {
                return Err(failed("Pairing failed. Try again."));
            };
            channel.send(&Message::Number { value: mine.clone() })?;
            let code = code(&channel.binding, &value, &mine);
            self.compare(channel, attempt, hello, code, key, address)
        };
        let result = run();
        self.end_attempt(attempt, result);
        Ok(())
    }

    /// Asks both people whether the codes are the same, and remembers the device if so.
    fn compare(
        &self,
        channel: &mut Channel,
        attempt: u64,
        theirs: &Hello,
        code: String,
        key: &str,
        address: SocketAddr,
    ) -> io::Result<String> {
        let name = clean_name(&theirs.name);
        self.change(|state| match state.step {
            Step::Calling { attempt: a } if a == attempt => {
                state.step = Step::Asking { attempt, name: name.clone(), code, answer: None };
                Ok(())
            }
            _ => Err(failed("Pairing was cancelled")),
        })?;
        let same = self.wait_for_answer(attempt);
        channel.send(&Message::Answer { yes: same == Some(true) })?;
        match same {
            Some(true) => {}
            Some(false) => return Err(failed("The codes were different, so the devices weren't paired")),
            None => return Err(failed("Pairing was cancelled")),
        }
        channel.patience(Some(COMPARING + Duration::from_secs(10)))?;
        let Ok(Message::Answer { yes: true }) = channel.receive() else {
            return Err(failed(format!("{name} didn't confirm the code")));
        };
        self.save(|data| {
            let known = data.peer(key).cloned().unwrap_or_default();
            data.peers.retain(|p| p.key != key);
            let address = if theirs.port == 0 { String::new() } else { address.to_string() };
            data.peers.push(Peer { key: key.to_owned(), name: name.clone(), address, synced: known.synced });
        })?;
        self.change(|state| {
            let link = state.links.entry(key.to_owned()).or_default();
            (link.present, link.problem) = (true, None);
            // The other device saves the pairing at the same moment.
            link.next = Some(Instant::now() + Duration::from_millis(500));
        });
        Ok(name)
    }

    /// `None` when it took too long or pairing was closed.
    fn wait_for_answer(&self, attempt: u64) -> Option<bool> {
        let answer = |step: &Step| match step {
            Step::Asking { attempt: a, answer, .. } if *a == attempt => Some(*answer),
            _ => None,
        };
        let waiting = |state: &mut crate::State| answer(&state.step) == Some(None);
        let result = self.news.wait_timeout_while(self.state(), COMPARING, waiting);
        let (state, _) = result.unwrap_or_else(std::sync::PoisonError::into_inner);
        answer(&state.step).flatten()
    }
}

/// Reads a file from the connection. The outer error means that the connection broke, the inner
/// one that the file couldn't be written or arrived changed.
fn download(channel: &mut Channel, path: &std::path::Path, size: u64, sha256: &str) -> io::Result<io::Result<()>> {
    let mut file = File::create(path);
    let mut hash = Sha256::new();
    let mut left = size;
    while left > 0 {
        let data = channel.receive_data()?;
        left = match left.checked_sub(data.len() as u64) {
            Some(left) if !data.is_empty() => left,
            _ => return Err(failed("The other device sent more than it said")),
        };
        hash.update(data);
        if let Ok(open) = &mut file
            && let Err(e) = open.write_all(data)
        {
            file = Err(e);
        }
    }
    let complete = file.and_then(|file| {
        if hex(&hash.finalize()) != sha256 {
            return Err(failed("it changed on the way"));
        }
        file.sync_all()
    });
    Ok(complete)
}
