//! Wire protocol shared by the native TCP transport and the wasm WebRTC
//! transport. Messages are length-prefixed on TCP; WebRTC data channels
//! preserve message boundaries, so there the payload alone is transmitted.

use crate::blockchain::block::Block;
use crate::blockchain::transaction::Transaction;
use std::io::{self, Read, Write};

pub const PROTOCOL_VERSION: u32 = 1;
pub const MAX_MESSAGE_SIZE: usize = 10 * 1024 * 1024;

#[repr(u8)]
enum MessageType {
    Hello = 0x01,
    Ping = 0x02,
    Pong = 0x03,
    Status = 0x04,
    GetBlock = 0x10,
    Block = 0x11,
    GetHeaders = 0x12,
    Headers = 0x13,
    Tx = 0x20,
    Peers = 0x30,
}

#[derive(Debug, Clone)]
pub enum Message {
    Hello {
        chain_id: u64,
        height: u64,
        version: u32,
    },
    Ping,
    Pong,
    Status {
        chain_id: u64,
        height: u64,
    },
    GetBlock(u64),
    Block(Block),
    GetHeaders {
        start: u64,
        count: u32,
    },
    Headers(Vec<Block>),
    Tx(Transaction),
    Peers(Vec<std::net::SocketAddr>),
}

pub fn write_message<W: Write>(writer: &mut W, msg: &Message) -> io::Result<()> {
    let payload = serialize_message(msg)?;
    let len = payload.len() as u32;
    writer.write_all(&len.to_le_bytes())?;
    writer.write_all(&payload)?;
    writer.flush()?;
    Ok(())
}

pub fn read_message<R: Read>(reader: &mut R) -> io::Result<Message> {
    let mut len_bytes = [0u8; 4];
    reader.read_exact(&mut len_bytes)?;
    let len = u32::from_le_bytes(len_bytes) as usize;
    if len > MAX_MESSAGE_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Message too large",
        ));
    }
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload)?;
    deserialize_message(&payload)
}

/// Serialize a [`Message`] to its wire payload (no length prefix). Used by
/// transports that preserve message boundaries (WebRTC data channels).
pub fn serialize_message(msg: &Message) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    match msg {
        Message::Hello {
            chain_id,
            height,
            version,
        } => {
            buf.push(MessageType::Hello as u8);
            buf.extend_from_slice(&chain_id.to_le_bytes());
            buf.extend_from_slice(&height.to_le_bytes());
            buf.extend_from_slice(&version.to_le_bytes());
        }
        Message::Ping => {
            buf.push(MessageType::Ping as u8);
        }
        Message::Pong => {
            buf.push(MessageType::Pong as u8);
        }
        Message::Status { chain_id, height } => {
            buf.push(MessageType::Status as u8);
            buf.extend_from_slice(&chain_id.to_le_bytes());
            buf.extend_from_slice(&height.to_le_bytes());
        }
        Message::GetBlock(height) => {
            buf.push(MessageType::GetBlock as u8);
            buf.extend_from_slice(&height.to_le_bytes());
        }
        Message::Block(block) => {
            buf.push(MessageType::Block as u8);
            let block_bytes = block.to_canonical_bytes();
            buf.extend_from_slice(&(block_bytes.len() as u32).to_le_bytes());
            buf.extend_from_slice(&block_bytes);
        }
        Message::GetHeaders { start, count } => {
            buf.push(MessageType::GetHeaders as u8);
            buf.extend_from_slice(&start.to_le_bytes());
            buf.extend_from_slice(&count.to_le_bytes());
        }
        Message::Headers(blocks) => {
            buf.push(MessageType::Headers as u8);
            buf.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
            for block in blocks {
                let bb = block.to_canonical_bytes();
                buf.extend_from_slice(&(bb.len() as u32).to_le_bytes());
                buf.extend_from_slice(&bb);
            }
        }
        Message::Tx(tx) => {
            buf.push(MessageType::Tx as u8);
            let tx_bytes = tx.to_canonical_bytes();
            buf.extend_from_slice(&(tx_bytes.len() as u32).to_le_bytes());
            buf.extend_from_slice(&tx_bytes);
        }
        Message::Peers(addrs) => {
            buf.push(MessageType::Peers as u8);
            buf.extend_from_slice(&(addrs.len() as u32).to_le_bytes());
            for addr in addrs {
                let s = addr.to_string();
                buf.extend_from_slice(&(s.len() as u32).to_le_bytes());
                buf.extend_from_slice(s.as_bytes());
            }
        }
    }
    Ok(buf)
}

/// Deserialize a [`Message`] from its wire payload (no length prefix).
pub fn deserialize_message(payload: &[u8]) -> io::Result<Message> {
    if payload.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Empty message"));
    }
    let msg_type = payload[0];
    let data = &payload[1..];
    match msg_type {
        0x01 => {
            if data.len() < 20 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid Hello"));
            }
            Ok(Message::Hello {
                chain_id: u64::from_le_bytes(data[0..8].try_into().unwrap()),
                height: u64::from_le_bytes(data[8..16].try_into().unwrap()),
                version: u32::from_le_bytes(data[16..20].try_into().unwrap()),
            })
        }
        0x02 => Ok(Message::Ping),
        0x03 => Ok(Message::Pong),
        0x04 => {
            if data.len() < 16 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid Status"));
            }
            Ok(Message::Status {
                chain_id: u64::from_le_bytes(data[0..8].try_into().unwrap()),
                height: u64::from_le_bytes(data[8..16].try_into().unwrap()),
            })
        }
        0x10 => {
            if data.len() < 8 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid GetBlock",
                ));
            }
            Ok(Message::GetBlock(u64::from_le_bytes(
                data[0..8].try_into().unwrap(),
            )))
        }
        0x11 => {
            if data.len() < 4 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid Block"));
            }
            let len = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
            if data.len() < 4 + len {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Block truncated",
                ));
            }
            let block = Block::from_canonical_bytes(&data[4..4 + len])
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid block data"))?;
            Ok(Message::Block(block))
        }
        0x12 => {
            if data.len() < 12 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid GetHeaders",
                ));
            }
            Ok(Message::GetHeaders {
                start: u64::from_le_bytes(data[0..8].try_into().unwrap()),
                count: u32::from_le_bytes(data[8..12].try_into().unwrap()),
            })
        }
        0x13 => {
            if data.len() < 4 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid Headers",
                ));
            }
            let count = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
            let mut blocks = Vec::new();
            let mut pos = 4;
            for _ in 0..count {
                if pos + 4 > data.len() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Headers truncated",
                    ));
                }
                let len = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
                pos += 4;
                if pos + len > data.len() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Header truncated",
                    ));
                }
                let b = Block::from_canonical_bytes(&data[pos..pos + len])
                    .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid header"))?;
                pos += len;
                blocks.push(b);
            }
            Ok(Message::Headers(blocks))
        }
        0x20 => {
            if data.len() < 4 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid Tx"));
            }
            let len = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
            if data.len() < 4 + len {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "Tx truncated"));
            }
            let tx = Transaction::from_canonical_bytes(&data[4..4 + len])
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid tx data"))?;
            Ok(Message::Tx(tx))
        }
        0x30 => {
            if data.len() < 4 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid Peers"));
            }
            let count = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
            let mut peers = Vec::new();
            let mut pos = 4;
            for _ in 0..count {
                if pos + 4 > data.len() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Peers truncated",
                    ));
                }
                let al = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
                pos += 4;
                if pos + al > data.len() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Peer addr truncated",
                    ));
                }
                let s = String::from_utf8_lossy(&data[pos..pos + al]);
                pos += al;
                if let Ok(a) = s.parse() {
                    peers.push(a);
                }
            }
            Ok(Message::Peers(peers))
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Unknown msg type: {:#04x}", msg_type),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ping_pong_roundtrip() {
        let mut buf = Vec::new();
        write_message(&mut buf, &Message::Ping).unwrap();
        let mut cursor = io::Cursor::new(&buf);
        let msg = read_message(&mut cursor).unwrap();
        assert!(matches!(msg, Message::Ping));
    }

    #[test]
    fn test_hello_roundtrip() {
        let msg = Message::Hello {
            chain_id: 1,
            height: 100,
            version: PROTOCOL_VERSION,
        };
        let mut buf = Vec::new();
        write_message(&mut buf, &msg).unwrap();
        let mut cursor = io::Cursor::new(&buf);
        let decoded = read_message(&mut cursor).unwrap();
        if let Message::Hello {
            chain_id,
            height,
            version,
        } = decoded
        {
            assert_eq!(chain_id, 1);
            assert_eq!(height, 100);
            assert_eq!(version, PROTOCOL_VERSION);
        } else {
            panic!("Wrong type");
        }
    }

    #[test]
    fn test_status_roundtrip() {
        let msg = Message::Status {
            chain_id: 42,
            height: 999,
        };
        let mut buf = Vec::new();
        write_message(&mut buf, &msg).unwrap();
        let mut cursor = io::Cursor::new(&buf);
        let decoded = read_message(&mut cursor).unwrap();
        if let Message::Status { chain_id, height } = decoded {
            assert_eq!(chain_id, 42);
            assert_eq!(height, 999);
        } else {
            panic!("Wrong type");
        }
    }

    #[test]
    fn test_message_too_large() {
        let data = vec![0u8; MAX_MESSAGE_SIZE + 100];
        let mut cursor = io::Cursor::new(data);
        let result = read_message(&mut cursor);
        assert!(result.is_err());
    }

    #[test]
    fn test_empty_message() {
        let data: Vec<u8> = vec![0, 0, 0, 0, 0];
        let mut cursor = io::Cursor::new(data);
        let result = read_message(&mut cursor);
        assert!(result.is_err());
    }

    #[test]
    fn test_serialize_deserialize_no_framing() {
        let msg = Message::Status {
            chain_id: 7,
            height: 1234,
        };
        let bytes = serialize_message(&msg).unwrap();
        let decoded = deserialize_message(&bytes).unwrap();
        match decoded {
            Message::Status { chain_id, height } => {
                assert_eq!(chain_id, 7);
                assert_eq!(height, 1234);
            }
            _ => panic!("Wrong type"),
        }
    }
}
