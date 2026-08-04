use crate::blockchain::block::Block;
use crate::blockchain::transaction::Transaction;
use crate::network::Network;

pub fn gossip_transaction(network: &std::sync::Arc<std::sync::Mutex<Network>>, tx: &Transaction) {
    let peers = {
        let net = network.lock().unwrap();
        let peers = net.peers.lock().unwrap();
        peers.values().map(|p| p.address).collect::<Vec<_>>()
    };

    let msg = crate::network::protocol::Message::Tx(tx.clone());
    for addr in peers {
        if let Ok(stream) = std::net::TcpStream::connect(addr) {
            let mut writer = std::io::BufWriter::new(stream);
            crate::network::protocol::write_message(&mut writer, &msg).ok();
        }
    }
}

pub fn gossip_block(network: &std::sync::Arc<std::sync::Mutex<Network>>, block: &Block) {
    let peers = {
        let net = network.lock().unwrap();
        let peers = net.peers.lock().unwrap();
        peers.values().map(|p| p.address).collect::<Vec<_>>()
    };

    let msg = crate::network::protocol::Message::Block(block.clone());
    for addr in peers {
        if let Ok(stream) = std::net::TcpStream::connect(addr) {
            let mut writer = std::io::BufWriter::new(stream);
            crate::network::protocol::write_message(&mut writer, &msg).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_gossip_placeholder() {
    }
}
