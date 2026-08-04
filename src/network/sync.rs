use crate::blockchain::chain::Chain;
use crate::blockchain::block::Block;
use crate::network::protocol;
use std::net::SocketAddr;
use std::io::{BufReader, BufWriter, Write};

pub fn sync_with_peer(
    chain: &mut Chain,
    peer_addr: SocketAddr,
) -> Result<(), Box<dyn std::error::Error>> {
    let stream = std::net::TcpStream::connect(peer_addr)?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(std::time::Duration::from_secs(10)))?;

    let mut writer = BufWriter::new(&stream);
    let hello = protocol::Message::Hello {
        chain_id: crate::blockchain::chain::CHAIN_ID,
        height: chain.height,
        version: protocol::PROTOCOL_VERSION,
    };
    protocol::write_message(&mut writer, &hello)?;
    writer.flush()?;

    let mut reader = BufReader::new(&stream);
    let status = protocol::read_message(&mut reader)?;

    let peer_height = match &status {
        protocol::Message::Status { height, .. } => *height,
        _ => return Err("Expected Status message".into()),
    };

    let our_height = chain.height;
    if peer_height > our_height {
        for h in (our_height + 1)..=peer_height {
            protocol::write_message(&mut writer, &protocol::Message::GetBlock(h))?;
            writer.flush()?;
            match protocol::read_message(&mut reader)? {
                protocol::Message::Block(block) => {
                    if block.header.height == h {
                        let secret = crate::crypto::signatures::SecretKey::generate();
                        chain.produce_block(block.transactions.clone(), &secret).ok();
                    }
                }
                _ => {}
            }
        }
    }

    Ok(())
}

pub fn request_headers(
    peer_addr: SocketAddr,
    start: u64,
    count: u32,
) -> Result<Vec<Block>, Box<dyn std::error::Error>> {
    let stream = std::net::TcpStream::connect(peer_addr)?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(std::time::Duration::from_secs(10)))?;

    let mut writer = BufWriter::new(&stream);
    protocol::write_message(&mut writer, &protocol::Message::GetHeaders { start, count })?;
    writer.flush()?;

    let mut reader = BufReader::new(&stream);
    match protocol::read_message(&mut reader)? {
        protocol::Message::Headers(blocks) => Ok(blocks),
        _ => Err("Expected Headers message".into()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_sync_placeholder() {
    }
}
