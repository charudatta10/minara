use crate::crypto::hashing::Hash;
use crate::crypto::signatures::PublicKey;
use serde::{Deserialize, Serialize};

pub const ADDRESS_SIZE: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord, Default)]
pub struct Address(pub [u8; ADDRESS_SIZE]);

impl Address {
    pub fn from_public_key(pubkey: &PublicKey) -> Self {
        let hash = Hash::from_data(pubkey.as_bytes());
        let mut addr = [0u8; ADDRESS_SIZE];
        addr.copy_from_slice(&hash.0[..ADDRESS_SIZE]);
        Address(addr)
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != ADDRESS_SIZE {
            return None;
        }
        let mut addr = [0u8; ADDRESS_SIZE];
        addr.copy_from_slice(bytes);
        Some(Address(addr))
    }

    pub fn to_hex(self) -> String {
        self.0.iter().map(|b| format!("{:02x}", b)).collect()
    }

    pub fn from_hex(hex: &str) -> Option<Self> {
        if hex.len() != ADDRESS_SIZE * 2 {
            return None;
        }
        let mut bytes = [0u8; ADDRESS_SIZE];
        for i in 0..ADDRESS_SIZE {
            bytes[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Address(bytes))
    }

    pub fn as_bytes(&self) -> &[u8; ADDRESS_SIZE] {
        &self.0
    }

    pub fn zero() -> Self {
        Address([0u8; ADDRESS_SIZE])
    }

    pub fn from_data(data: &[u8]) -> Self {
        let hash = Hash::from_data(data);
        let mut addr = [0u8; ADDRESS_SIZE];
        addr.copy_from_slice(&hash.0[..ADDRESS_SIZE]);
        Address(addr)
    }
}

impl std::fmt::Debug for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Addr({})", self.to_hex())
    }
}

impl std::fmt::Display for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_hex())
    }
}

impl std::str::FromStr for Address {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Address::from_hex(s).ok_or_else(|| format!("Invalid address: {}", s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::signatures::SecretKey;

    #[test]
    fn test_address_deterministic() {
        let secret = SecretKey::generate();
        let pubkey = secret.public_key();
        let addr1 = Address::from_public_key(&pubkey);
        let addr2 = Address::from_public_key(&pubkey);
        assert_eq!(addr1, addr2);
    }

    #[test]
    fn test_different_keys_different_addresses() {
        let secret1 = SecretKey::generate();
        let secret2 = SecretKey::generate();
        let addr1 = Address::from_public_key(&secret1.public_key());
        let addr2 = Address::from_public_key(&secret2.public_key());
        assert_ne!(addr1, addr2);
    }

    #[test]
    fn test_address_hex_roundtrip() {
        let secret = SecretKey::generate();
        let addr = Address::from_public_key(&secret.public_key());
        let hex = addr.to_hex();
        let addr2 = Address::from_hex(&hex).unwrap();
        assert_eq!(addr, addr2);
    }

    #[test]
    fn test_invalid_address_hex() {
        assert!(Address::from_hex("not_hex").is_none());
        assert!(Address::from_hex("abcd").is_none());
    }

    #[test]
    fn test_address_display() {
        let addr = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        assert_eq!(addr.to_hex(), "0000000000000000000000000000000000000001");
    }
}
