//! Finds the other devices on the network with mDNS, also known as Bonjour. On iOS the app does
//! this with the system's own service, because iOS doesn't let apps send such messages.

use std::net::SocketAddr;
use std::sync::Weak;
use std::thread;

use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo};

use crate::{Advert, Devices, SERVICE};

pub struct Discovery {
    daemon: ServiceDaemon,
}

fn kind() -> String {
    format!("{SERVICE}.local.")
}

impl Discovery {
    pub fn start(devices: Weak<Devices>) -> Result<Self, mdns_sd::Error> {
        let daemon = ServiceDaemon::new()?;
        daemon.disable_interface(IfKind::IPv6)?;
        let events = daemon.browse(&kind())?;
        thread::spawn(move || {
            // Ends when the daemon is shut down.
            while let Ok(event) = events.recv() {
                let Some(devices) = devices.upgrade() else { return };
                match event {
                    ServiceEvent::ServiceResolved(service) => {
                        let addresses = service
                            .get_addresses_v4()
                            .into_iter()
                            .map(|ip| SocketAddr::from((ip, service.get_port())));
                        devices.found(
                            instance(service.get_fullname()),
                            service.get_property_val_str("name"),
                            addresses.collect(),
                        );
                    }
                    ServiceEvent::ServiceRemoved(_, name) => devices.lost(instance(&name)),
                    _ => {}
                }
            }
        });
        Ok(Self { daemon })
    }

    pub fn advertise(&self, advert: &Advert) -> Result<(), mdns_sd::Error> {
        let properties: Vec<(&str, &str)> = advert.name.iter().map(|n| ("name", n.as_str())).collect();
        let host = format!("dropfold-{}.local.", advert.id);
        let service = ServiceInfo::new(&kind(), &advert.id, &host, "", advert.port, &properties[..])?;
        self.daemon.register(service.enable_addr_auto())
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        // Tells the others that this device is leaving. Fails only if the daemon is gone.
        let _ = self.daemon.shutdown();
    }
}

fn instance(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}
