pub mod discovery;
pub mod gossip;
pub mod protocol;
pub mod sync;

use crate::blockchain::chain::Chain;
use crate::crypto::signatures::SecretKey;
use crate::crypto::Address;
use crate::network::gossip::gossip_block;
use std::collections::HashMap;
use std::io::{BufReader, BufWriter, Write};
use std::net::{TcpListener, TcpStream, SocketAddr, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_PEERS: usize = 50;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const READ_TIMEOUT: Duration = Duration::from_secs(10);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const RPC_PORT: u16 = 7334;
const P2P_PORT: u16 = 7333;

pub struct Network {
    peers: Arc<Mutex<HashMap<Address, PeerInfo>>>,
    chain: Arc<Mutex<Chain>>,
    secret: SecretKey,
    is_validator: bool,
}

#[derive(Debug, Clone)]
pub struct PeerInfo {
    pub address: SocketAddr,
    pub chain_height: u64,
    pub last_seen: std::time::Instant,
}

impl Network {
    pub fn new(chain: Chain, secret: SecretKey, is_validator: bool) -> Self {
        Network {
            peers: Arc::new(Mutex::new(HashMap::new())),
            chain: Arc::new(Mutex::new(chain)),
            secret,
            is_validator,
        }
    }

    pub fn start(&self, bootstrap_peer: Option<&str>) -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind(format!("0.0.0.0:{}", P2P_PORT))?;
        listener.set_nonblocking(true)?;

        if let Some(peer) = bootstrap_peer {
            if let Ok(addr) = peer.to_socket_addrs() {
                if let Some(addr) = addr.into_iter().next() {
                    if let Err(e) = self.connect_to_peer(addr) {
                        eprintln!("Failed to connect to bootstrap peer: {}", e);
                    }
                }
            }
        }

        let rpc_handle = std::thread::spawn(|| {
            if let Err(e) = crate::rpc::start_rpc_server(RPC_PORT) {
                eprintln!("RPC server error: {}", e);
            }
        });

        let explorer_handle = std::thread::spawn(|| {
            if let Err(e) = crate::explorer::start_explorer_server(7334) {
                eprintln!("Explorer server error: {}", e);
            }
        });

        let network = Arc::new(Mutex::new(self.clone()));

        let network_clone = network.clone();
        let p2p_handle = std::thread::spawn(move || {
            Self::p2p_loop(listener, network_clone);
        });

        let network_clone2 = network.clone();
        let consensus_handle = std::thread::spawn(move || {
            Self::consensus_loop(network_clone2);
        });

        rpc_handle.join().unwrap_or(());
        explorer_handle.join().unwrap_or(());
        p2p_handle.join().unwrap_or(());
        consensus_handle.join().unwrap_or(());

        Ok(())
    }

    fn p2p_loop(listener: TcpListener, network: Arc<Mutex<Network>>) {
        loop {
            match listener.accept() {
                Ok((stream, _addr)) => {
                    stream.set_read_timeout(Some(READ_TIMEOUT)).ok();
                    stream.set_write_timeout(Some(WRITE_TIMEOUT)).ok();
                    let network = network.clone();
                    std::thread::spawn(move || {
                        Self::handle_connection(stream, network);
                    });
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }

    fn consensus_loop(network: Arc<Mutex<Network>>) {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let net = network.lock().unwrap();
            if !net.is_validator {
                continue;
            }
            let height = {
                let chain = net.chain.lock().unwrap();
                chain.height + 1
            };
            let timestamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs();

            if net.consensus().should_produce_block(height, timestamp) {
                let mut chain = net.chain.lock().unwrap();
                let pending_txs = Vec::new();
                match chain.produce_block(pending_txs, &net.secret) {
                    Ok(block) => {
                        println!("Produced block #{}", block.header.height);
                        drop(chain);
                        gossip_block(&network, &block);
                    }
                    Err(e) => {
                        eprintln!("Failed to produce block: {}", e);
                    }
                }
            }
        }
    }

    fn handle_connection(stream: TcpStream, network: Arc<Mutex<Network>>) {
        let read_stream = stream.try_clone().unwrap();
        let mut writer = BufWriter::new(stream);

        loop {
            match protocol::read_message(&mut BufReader::new(read_stream.try_clone().unwrap())) {
                Ok(msg) => {
                    let response = Self::process_message(msg, &network);
                    if let Some(resp) = response {
                        if protocol::write_message(&mut writer, &resp).is_err() {
                            break;
                        }
                        writer.flush().ok();
                    }
                }
                Err(_) => break,
            }
        }

        let net = network.lock().unwrap();
        let my_addr = Address::from_public_key(&net.secret.public_key());
        net.peers.lock().unwrap().remove(&my_addr);
    }

    fn process_message(
        msg: protocol::Message,
        network: &Arc<Mutex<Network>>,
    ) -> Option<protocol::Message> {
        match msg {
            protocol::Message::Hello { .. } => {
                let height = {
                    let net = network.lock().unwrap();
                    let chain = net.chain.lock().unwrap();
                    chain.height
                };
                Some(protocol::Message::Status {
                    chain_id: crate::blockchain::chain::CHAIN_ID,
                    height,
                })
            }
            protocol::Message::Ping => Some(protocol::Message::Pong),
            protocol::Message::GetBlock(height) => {
                let net = network.lock().unwrap();
                let chain = net.chain.lock().unwrap();
                match chain.get_block(height) {
                    Ok(Some(block)) => Some(protocol::Message::Block(block)),
                    _ => None,
                }
            }
            protocol::Message::Tx(tx) => {
                let net = network.lock().unwrap();
                let mut chain = net.chain.lock().unwrap();
                if let Err(e) = chain.apply_transaction(&tx) {
                    eprintln!("Failed to apply transaction: {}", e);
                }
                None
            }
            protocol::Message::Block(_block) => {
                None
            }
            _ => None,
        }
    }

    fn connect_to_peer(&self, addr: SocketAddr) -> Result<(), Box<dyn std::error::Error>> {
        let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)?;
        stream.set_read_timeout(Some(READ_TIMEOUT))?;
        stream.set_write_timeout(Some(WRITE_TIMEOUT))?;

        let mut writer = BufWriter::new(&stream);
        let hello = protocol::Message::Hello {
            chain_id: crate::blockchain::chain::CHAIN_ID,
            height: self.chain.lock().unwrap().height,
            version: 1,
        };
        protocol::write_message(&mut writer, &hello)?;
        writer.flush()?;

        let mut reader = BufReader::new(&stream);
        match protocol::read_message(&mut reader)? {
            protocol::Message::Status { chain_id, height } => {
                if chain_id != crate::blockchain::chain::CHAIN_ID {
                    return Err("Chain ID mismatch".into());
                }
                let peer_addr = Address::from_public_key(&self.secret.public_key());
                self.peers.lock().unwrap().insert(
                    peer_addr,
                    PeerInfo {
                        address: addr,
                        chain_height: height,
                        last_seen: std::time::Instant::now(),
                    },
                );
                Ok(())
            }
            _ => Err("Expected Status message".into()),
        }
    }

    fn clone(&self) -> Self {
        Network {
            peers: Arc::clone(&self.peers),
            chain: Arc::clone(&self.chain),
            secret: SecretKey(self.secret.0),
            is_validator: self.is_validator,
        }
    }

    fn consensus(&self) -> crate::consensus::Consensus {
        let validators: Vec<Address> = self.peers.lock().unwrap().keys().copied().collect();
        let vs = crate::consensus::ValidatorSet::new(validators, Some(SecretKey(self.secret.0)));
        crate::consensus::Consensus::new(vs, crate::blockchain::chain::BLOCK_INTERVAL)
    }
}

pub fn start_node(
    is_validator: bool,
    bootstrap_peer: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let chain = Chain::open()?;
    let key_file = crate::blockchain::chain::data_dir().join("validator.key");

    let secret = if key_file.exists() {
        let key_hex = std::fs::read_to_string(&key_file)?;
        SecretKey::from_hex(key_hex.trim())
            .ok_or("Invalid validator key")?
    } else {
        let secret = SecretKey::generate();
        std::fs::write(&key_file, secret.to_hex())?;
        secret
    };

    let network = Network::new(chain, secret, is_validator);
    println!("Starting node...");
    println!("P2P port: {}", P2P_PORT);
    println!("RPC port: {}", RPC_PORT);
    println!("Explorer: http://127.0.0.1:{}/", RPC_PORT);

    network.start(bootstrap_peer)
}

pub fn list_peers() -> Result<(), Box<dyn std::error::Error>> {
    println!("Peers:");
    println!("  (No peers connected)");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_network_constants() {
        assert_eq!(P2P_PORT, 7333);
        assert_eq!(RPC_PORT, 7334);
    }
}
