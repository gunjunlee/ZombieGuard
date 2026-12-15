//! The trusted launcher selects exactly one UDP peer before starting the JVM.
use anyhow::{Context, Result, ensure};
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};

pub struct Session {
    pub server: SocketAddrV4,
    pub client_port: u16,
    #[cfg(target_os = "macos")]
    relay: Relay,
}

fn endpoint(input: &str) -> Result<SocketAddrV4> {
    let (host, port) = input.split_once(':').unwrap_or((input, "16261"));
    let ip: Ipv4Addr = host.parse()?;
    ensure!(
        ip.octets()[0] != 0 && ip.octets()[0] < 224,
        "expected a unicast IPv4 address"
    );
    ensure!(matches!(port, "16261" | "16262"), "unsupported game port");
    Ok(SocketAddrV4::new(ip, port.parse()?))
}

impl Session {
    pub fn new(input: &str) -> Result<Self> {
        let server = endpoint(input).context("invalid server address")?;
        let client = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        let client_port = client.local_addr()?.port();
        Ok(Self {
            server,
            client_port,
            #[cfg(target_os = "macos")]
            relay: Relay::new(server, client_port)?,
        })
    }

    pub fn agent_args(&self) -> String {
        let args = format!(
            ",client_port={},server_ip={},server_port={}",
            self.client_port,
            self.server.ip(),
            self.server.port()
        );
        #[cfg(target_os = "macos")]
        let args = format!("{args},relay_port={}", self.relay_port());
        args
    }

    #[cfg(target_os = "macos")]
    pub fn relay_port(&self) -> u16 {
        self.relay.port
    }

    #[cfg(target_os = "macos")]
    pub fn run<T>(&self, game: impl FnOnce() -> T) -> T {
        self.relay.run(game)
    }
}

// Seatbelt cannot express remote IPv4 addresses. The game can only talk to
// loopback. Each connected socket filters incoming datagrams by address AND port.
#[cfg(target_os = "macos")]
struct Relay {
    game: UdpSocket,
    server: UdpSocket,
    port: u16,
    _guards: Vec<UdpSocket>,
}

#[cfg(target_os = "macos")]
impl Relay {
    // Seatbelt considers other addresses assigned to the Mac local too. Reserve
    // both ports on those addresses, without accepting traffic from any peer.
    fn reserve(ports: [u16; 2]) -> Result<Vec<UdpSocket>> {
        use std::net::SocketAddr;
        let mut addresses = std::collections::HashSet::new();
        for addr in nix::ifaddrs::getifaddrs()?.filter_map(|i| i.address) {
            let ip = addr
                .as_sockaddr_in()
                .copied()
                .map(SocketAddr::from)
                .or_else(|| addr.as_sockaddr_in6().copied().map(SocketAddr::from));
            if let Some(mut addr) = ip
                && addr.ip() != Ipv4Addr::LOCALHOST
            {
                for port in ports {
                    addr.set_port(port);
                    addresses.insert(addr);
                }
            }
        }
        let mut guards = Vec::new();
        for addr in addresses {
            let guard = UdpSocket::bind(addr)?;
            guard.connect(addr)?;
            guards.push(guard);
        }
        Ok(guards)
    }

    fn new(peer: SocketAddrV4, client: u16) -> Result<Self> {
        use std::time::Duration;
        let game = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = game.local_addr()?.port();
        game.connect((Ipv4Addr::LOCALHOST, client))?;
        let server = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        server.connect(peer)?;
        let guards = Self::reserve([client, port])?;
        for socket in [&game, &server] {
            socket.set_read_timeout(Some(Duration::from_millis(200)))?;
            socket.set_write_timeout(Some(Duration::from_millis(200)))?;
        }
        Ok(Self {
            game,
            server,
            port,
            _guards: guards,
        })
    }

    fn run<T>(&self, game: impl FnOnce() -> T) -> T {
        use std::sync::atomic::{AtomicBool, Ordering};
        struct Stop<'a>(&'a AtomicBool);
        impl Drop for Stop<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let _stop = Stop(&done);
            for (src, dst) in [(&self.game, &self.server), (&self.server, &self.game)] {
                let done = &done;
                scope.spawn(move || {
                    let mut buf = [0u8; 65535];
                    while !done.load(Ordering::Relaxed) {
                        // UDP can drop packets or return asynchronous ICMP errors.
                        if let Ok(n) = src.recv(&mut buf) {
                            let _ = dst.send(&buf[..n]);
                        }
                    }
                });
            }
            game()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn other_local_addresses_cannot_claim_game_ports() -> Result<()> {
        let session = Session::new("127.0.0.1")?;
        assert!(!session.relay._guards.is_empty());
        for guard in &session.relay._guards {
            let address = guard.local_addr()?;
            assert_eq!(guard.peer_addr()?, address);
            assert!(UdpSocket::bind(address).is_err());
        }
        Ok(())
    }

    #[test]
    fn one_numeric_server_only() {
        assert_eq!(
            endpoint("192.0.2.1").unwrap().to_string(),
            "192.0.2.1:16261"
        );
        assert_eq!(endpoint("192.0.2.1:16262").unwrap().port(), 16262);
        for input in [
            "",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "localhost",
            "::1",
            "192.0.2.1:53",
            "192.0.2.1:",
            "192.0.2.1/24",
            "1.2.3.4,policy=allow-all",
        ] {
            assert!(endpoint(input).is_err(), "{input}");
        }
    }
}
