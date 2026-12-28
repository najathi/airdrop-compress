//! An encrypted connection between two devices: the Noise protocol, pattern XX, over TCP. Both
//! sides prove who they are with the key their device was paired with.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use snow::{Builder, HandshakeState, TransportState};

const PATTERN: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"dropfold-sync-1";
/// Largest message of the Noise protocol, and what fits in one after its seal.
const LARGEST: usize = 65535;
const ROOM: usize = LARGEST - 16;
/// File contents per message, after its first byte.
pub const CHUNK: usize = ROOM - 1;
const PATIENCE: Duration = Duration::from_secs(20);
/// For the greeting, which takes both sides only a moment.
const FIRST_PATIENCE: Duration = Duration::from_secs(5);

const TEXT: u8 = 1;
const DATA: u8 = 2;

fn broken(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("The connection isn't valid: {e}"))
}

fn builder(key: &[u8]) -> io::Result<Builder<'_>> {
    let pattern = PATTERN.parse().map_err(broken)?;
    Builder::new(pattern).local_private_key(key).and_then(|b| b.prologue(PROLOGUE)).map_err(broken)
}

/// A new private key.
pub fn new_key() -> io::Result<Vec<u8>> {
    let pattern = PATTERN.parse().map_err(broken)?;
    Ok(Builder::new(pattern).generate_keypair().map_err(broken)?.private)
}

/// The public key that belongs to a private one.
pub fn public_key(key: &[u8]) -> io::Result<Vec<u8>> {
    use snow::params::DHChoice;
    use snow::resolvers::{CryptoResolver, DefaultResolver};
    let mut dh = DefaultResolver.resolve_dh(&DHChoice::Curve25519).ok_or_else(|| broken("no Curve25519"))?;
    dh.set(key);
    Ok(dh.pubkey().to_vec())
}

pub struct Channel {
    stream: TcpStream,
    noise: TransportState,
    /// The other device's public key.
    pub remote: Vec<u8>,
    /// The same on both sides of one connection, and different for every other one.
    pub binding: Vec<u8>,
    sealed: Vec<u8>,
    open: Vec<u8>,
}

fn write_part(stream: &mut TcpStream, part: &[u8]) -> io::Result<()> {
    let length = u16::try_from(part.len()).map_err(broken)?;
    stream.write_all(&[&length.to_be_bytes(), part].concat())
}

fn read_part<'a>(stream: &mut TcpStream, buffer: &'a mut [u8]) -> io::Result<&'a [u8]> {
    let mut length = [0; 2];
    stream.read_exact(&mut length)?;
    let part = &mut buffer[..usize::from(u16::from_be_bytes(length))];
    stream.read_exact(part)?;
    Ok(part)
}

/// Apple's systems refuse options for a connection that the other side has just closed. What it
/// said before that can still be read, and after that reading ends at once, so nothing is lost.
fn unless_closed(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => Ok(()),
        other => other,
    }
}

impl Channel {
    /// For the side that called.
    pub fn call(stream: TcpStream, key: &[u8]) -> io::Result<Self> {
        let noise = builder(key)?.build_initiator().map_err(broken)?;
        Self::greet(stream, noise)
    }

    /// For the side that was called.
    pub fn answer(stream: TcpStream, key: &[u8]) -> io::Result<Self> {
        let noise = builder(key)?.build_responder().map_err(broken)?;
        Self::greet(stream, noise)
    }

    fn greet(mut stream: TcpStream, mut noise: HandshakeState) -> io::Result<Self> {
        unless_closed(stream.set_nodelay(true))?;
        unless_closed(stream.set_read_timeout(Some(FIRST_PATIENCE)))?;
        unless_closed(stream.set_write_timeout(Some(PATIENCE)))?;
        let (mut sealed, mut open) = (vec![0; LARGEST], vec![0; LARGEST]);
        while !noise.is_handshake_finished() {
            if noise.is_my_turn() {
                let length = noise.write_message(&[], &mut sealed).map_err(broken)?;
                write_part(&mut stream, &sealed[..length])?;
            } else {
                let part = read_part(&mut stream, &mut sealed)?;
                noise.read_message(part, &mut open).map_err(broken)?;
            }
        }
        let remote = noise.get_remote_static().ok_or_else(|| broken("no key"))?.to_vec();
        let binding = noise.get_handshake_hash().to_vec();
        let noise = noise.into_transport_mode().map_err(broken)?;
        unless_closed(stream.set_read_timeout(Some(PATIENCE)))?;
        Ok(Self { stream, noise, remote, binding, sealed, open })
    }

    /// How long to wait for the other side; `None` for the usual time.
    pub fn patience(&self, time: Option<Duration>) -> io::Result<()> {
        unless_closed(self.stream.set_read_timeout(Some(time.unwrap_or(PATIENCE))))
    }

    fn write(&mut self, kind: u8, content: &[u8]) -> io::Result<()> {
        if content.len() > CHUNK {
            return Err(broken("message too long"));
        }
        let length = self.noise.write_message(&[&[kind], content].concat(), &mut self.sealed).map_err(broken)?;
        write_part(&mut self.stream, &self.sealed[..length])
    }

    fn read(&mut self, kind: u8) -> io::Result<&[u8]> {
        let part = read_part(&mut self.stream, &mut self.sealed)?;
        let length = self.noise.read_message(part, &mut self.open).map_err(broken)?;
        match self.open[..length].split_first() {
            Some((first, content)) if *first == kind => Ok(content),
            _ => Err(broken("unexpected message")),
        }
    }

    pub fn send(&mut self, message: &impl Serialize) -> io::Result<()> {
        self.write(TEXT, &serde_json::to_vec(message)?)
    }

    pub fn receive<T: DeserializeOwned>(&mut self) -> io::Result<T> {
        serde_json::from_slice(self.read(TEXT)?).map_err(broken)
    }

    pub fn send_data(&mut self, data: &[u8]) -> io::Result<()> {
        self.write(DATA, data)
    }

    pub fn receive_data(&mut self) -> io::Result<&[u8]> {
        self.read(DATA)
    }
}

/// What the devices say to each other.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum Message {
    Hello(Hello),
    Refused {
        why: Refusal,
    },
    /// Pairing: the hash of a random number, before the other side's is known.
    Commit {
        sha256: String,
    },
    /// Pairing: a random number.
    Number {
        value: String,
    },
    /// Pairing: whether the person said that both devices show the same code.
    Answer {
        yes: bool,
    },
    Offer {
        name: String,
        size: u64,
        sha256: String,
    },
    /// Send the offered file.
    Want,
    /// The offered file isn't needed, now or later.
    Enough,
    Saved,
    /// The file arrived changed or couldn't be saved. Offer it again another time.
    Failed,
    /// No more files from this side.
    Done,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Hello {
    pub pairing: bool,
    pub name: String,
    /// Where this device can be called back.
    pub port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<crate::store::Shared>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    NotPaired,
    NotPairing,
    Busy,
}

#[cfg(all(test, target_vendor = "apple"))]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    // Apple's systems refuse options once the other side hung up with something left unread.
    #[test]
    fn what_was_said_before_hanging_up_still_arrives() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (said, heard) = std::sync::mpsc::channel();
        let other = thread::spawn(move || {
            let key = new_key().unwrap();
            let mut channel = Channel::answer(listener.accept().unwrap().0, &key).unwrap();
            heard.recv().unwrap();
            thread::sleep(Duration::from_millis(50));
            channel.send(&"no").unwrap();
        });
        let key = new_key().unwrap();
        let mut channel = Channel::call(TcpStream::connect(address).unwrap(), &key).unwrap();
        channel.send(&"never read").unwrap();
        said.send(()).unwrap();
        other.join().unwrap();
        thread::sleep(Duration::from_millis(50));
        channel.patience(None).unwrap();
        assert_eq!(channel.receive::<String>().unwrap(), "no");
        assert!(channel.receive::<String>().is_err());
    }
}
