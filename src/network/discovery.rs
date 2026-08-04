use std::collections::HashSet;
use std::net::SocketAddr;

pub struct Discovery {
    known_peers: HashSet<SocketAddr>,
    max_peers: usize,
}

impl Discovery {
    pub fn new(max_peers: usize) -> Self {
        Discovery {
            known_peers: HashSet::new(),
            max_peers,
        }
    }

    pub fn add_peer(&mut self, addr: SocketAddr) -> bool {
        if self.known_peers.len() >= self.max_peers {
            return false;
        }
        self.known_peers.insert(addr)
    }

    pub fn remove_peer(&mut self, addr: &SocketAddr) {
        self.known_peers.remove(addr);
    }

    pub fn get_peers(&self) -> Vec<SocketAddr> {
        self.known_peers.iter().copied().collect()
    }

    pub fn peer_count(&self) -> usize {
        self.known_peers.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_discovery_add_remove() {
        let mut disc = Discovery::new(5);
        let addr: SocketAddr = "127.0.0.1:8080".parse().unwrap();
        assert!(disc.add_peer(addr));
        assert_eq!(disc.peer_count(), 1);
        disc.remove_peer(&addr);
        assert_eq!(disc.peer_count(), 0);
    }

    #[test]
    fn test_discovery_max_peers() {
        let mut disc = Discovery::new(2);
        let addr1: SocketAddr = "127.0.0.1:8080".parse().unwrap();
        let addr2: SocketAddr = "127.0.0.1:8081".parse().unwrap();
        let addr3: SocketAddr = "127.0.0.1:8082".parse().unwrap();
        assert!(disc.add_peer(addr1));
        assert!(disc.add_peer(addr2));
        assert!(!disc.add_peer(addr3));
    }
}
