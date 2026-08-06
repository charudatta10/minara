use crate::blockchain::transaction::Transaction;
use crate::crypto::hashing::{Hash, HASH_SIZE};
use crate::crypto::signatures::{SecretKey, Signature};
use crate::crypto::Address;
use serde::{Deserialize, Serialize};

pub const BLOCK_VERSION: u8 = 1;
pub const MAX_BLOCK_SIZE: usize = 1_000_000;
pub const MAX_TRANSACTIONS_PER_BLOCK: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockHeader {
    pub version: u8,
    pub height: u64,
    pub previous_hash: Hash,
    pub state_root: Hash,
    pub transaction_root: Hash,
    pub timestamp: u64,
    pub validator: Address,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Block {
    pub header: BlockHeader,
    pub transactions: Vec<Transaction>,
    pub signature: Signature,
    pub hash: Hash,
}

impl Block {
    pub fn new(
        height: u64,
        previous_hash: Hash,
        state_root: Hash,
        transactions: Vec<Transaction>,
        timestamp: u64,
        validator: Address,
        secret: &SecretKey,
    ) -> Self {
        let tx_root = compute_transaction_root(&transactions);
        let header = BlockHeader {
            version: BLOCK_VERSION,
            height,
            previous_hash,
            state_root,
            transaction_root: tx_root,
            timestamp,
            validator,
        };

        let signing_data = header.signing_data();
        let signature = secret.sign(&signing_data);

        let mut block = Block {
            header,
            transactions,
            signature,
            hash: Hash::zero(),
        };
        block.hash = Hash::from_data(&block.to_canonical_bytes());
        block
    }

    pub fn genesis(validator: Address, secret: &SecretKey, genesis_timestamp: u64) -> Self {
        Block::new(
            0,
            Hash::zero(),
            Hash::zero(),
            Vec::new(),
            genesis_timestamp,
            validator,
            secret,
        )
    }

    pub fn header_signing_data(&self) -> Vec<u8> {
        self.header.signing_data()
    }

    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut data = Vec::new();
        data.push(self.header.version);
        data.extend_from_slice(&self.header.height.to_le_bytes());
        data.extend_from_slice(self.header.previous_hash.as_bytes());
        data.extend_from_slice(self.header.state_root.as_bytes());
        data.extend_from_slice(self.header.transaction_root.as_bytes());
        data.extend_from_slice(&self.header.timestamp.to_le_bytes());
        data.extend_from_slice(self.header.validator.as_bytes());

        data.extend_from_slice(&(self.transactions.len() as u32).to_le_bytes());
        for tx in &self.transactions {
            let tx_bytes = tx.to_canonical_bytes();
            data.extend_from_slice(&(tx_bytes.len() as u32).to_le_bytes());
            data.extend_from_slice(&tx_bytes);
        }
        data.extend_from_slice(self.signature.as_bytes());
        data
    }

    pub fn from_canonical_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 1 + 8 + HASH_SIZE + HASH_SIZE + HASH_SIZE + 8 + 20 + 4 + 64 {
            return None;
        }
        let mut pos = 0;

        let version = bytes[pos];
        pos += 1;

        let height = u64::from_le_bytes(bytes[pos..pos + 8].try_into().ok()?);
        pos += 8;

        let previous_hash = Hash(bytes[pos..pos + HASH_SIZE].try_into().ok()?);
        pos += HASH_SIZE;

        let state_root = Hash(bytes[pos..pos + HASH_SIZE].try_into().ok()?);
        pos += HASH_SIZE;

        let transaction_root = Hash(bytes[pos..pos + HASH_SIZE].try_into().ok()?);
        pos += HASH_SIZE;

        let timestamp = u64::from_le_bytes(bytes[pos..pos + 8].try_into().ok()?);
        pos += 8;

        let validator = Address::from_bytes(&bytes[pos..pos + 20])?;
        pos += 20;

        let tx_count = u32::from_le_bytes(bytes[pos..pos + 4].try_into().ok()?) as usize;
        pos += 4;

        let mut transactions = Vec::new();
        for _ in 0..tx_count {
            let tx_len = u32::from_le_bytes(bytes[pos..pos + 4].try_into().ok()?) as usize;
            pos += 4;
            if pos + tx_len > bytes.len() {
                return None;
            }
            let tx = Transaction::from_canonical_bytes(&bytes[pos..pos + tx_len])?;
            pos += tx_len;
            transactions.push(tx);
        }

        if pos + 64 > bytes.len() {
            return None;
        }
        let sig_bytes: [u8; 64] = bytes[pos..pos + 64].try_into().ok()?;
        let signature = Signature(sig_bytes);

        let header = BlockHeader {
            version,
            height,
            previous_hash,
            state_root,
            transaction_root,
            timestamp,
            validator,
        };

        let mut block = Block {
            header,
            transactions,
            signature,
            hash: Hash::zero(),
        };
        block.hash = Hash::from_data(&block.to_canonical_bytes());
        Some(block)
    }
}

impl BlockHeader {
    pub fn signing_data(&self) -> Vec<u8> {
        let mut data = Vec::new();
        data.push(self.version);
        data.extend_from_slice(&self.height.to_le_bytes());
        data.extend_from_slice(self.previous_hash.as_bytes());
        data.extend_from_slice(self.state_root.as_bytes());
        data.extend_from_slice(self.transaction_root.as_bytes());
        data.extend_from_slice(&self.timestamp.to_le_bytes());
        data.extend_from_slice(self.validator.as_bytes());
        data
    }
}

pub fn compute_transaction_root(transactions: &[Transaction]) -> Hash {
    if transactions.is_empty() {
        return Hash::zero();
    }
    let mut hasher = blake3::Hasher::new();
    for tx in transactions {
        let tx_hash = tx.hash();
        hasher.update(tx_hash.as_bytes());
    }
    let result = hasher.finalize();
    let mut hash = [0u8; HASH_SIZE];
    hash.copy_from_slice(result.as_bytes());
    Hash(hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blockchain::transaction::Payload;

    fn make_test_block(height: u64, prev_hash: Hash) -> Block {
        let secret = SecretKey::generate();
        let validator = Address::from_public_key(&secret.public_key());
        Block::new(
            height,
            prev_hash,
            Hash::zero(),
            Vec::new(),
            1000,
            validator,
            &secret,
        )
    }

    #[test]
    fn test_genesis_block() {
        let block = make_test_block(0, Hash::zero());
        assert_eq!(block.header.height, 0);
        assert_eq!(block.header.previous_hash, Hash::zero());
        assert!(block.transactions.is_empty());
    }

    #[test]
    fn test_block_serialization_roundtrip() {
        let block = make_test_block(1, Hash::zero());
        let bytes = block.to_canonical_bytes();
        let block2 = Block::from_canonical_bytes(&bytes).unwrap();
        assert_eq!(block.hash, block2.hash);
        assert_eq!(block.header.height, block2.header.height);
    }

    #[test]
    fn test_block_with_transactions() {
        let secret = SecretKey::generate();
        let validator = Address::from_public_key(&secret.public_key());
        let sender_secret = SecretKey::generate();
        let sender = Address::from_public_key(&sender_secret.public_key());

        let tx = Transaction::new(
            sender,
            0,
            21000,
            1,
            Payload::Transfer {
                to: Address::from_hex("0000000000000000000000000000000000000001").unwrap(),
                amount: 100,
            },
            &sender_secret,
        );

        let block = Block::new(
            1,
            Hash::zero(),
            Hash::zero(),
            vec![tx],
            1000,
            validator,
            &secret,
        );

        assert_eq!(block.transactions.len(), 1);
        assert_ne!(block.header.transaction_root, Hash::zero());
    }

    #[test]
    fn test_transaction_root_empty() {
        let root = compute_transaction_root(&[]);
        assert_eq!(root, Hash::zero());
    }

    #[test]
    fn test_transaction_root_deterministic() {
        let secret = SecretKey::generate();
        let sender = Address::from_public_key(&secret.public_key());
        let tx = Transaction::new(
            sender,
            0,
            21000,
            1,
            Payload::Transfer {
                to: Address::from_hex("0000000000000000000000000000000000000001").unwrap(),
                amount: 100,
            },
            &secret,
        );
        let root1 = compute_transaction_root(std::slice::from_ref(&tx));
        let root2 = compute_transaction_root(&[tx]);
        assert_eq!(root1, root2);
    }

    #[test]
    fn test_block_hash_deterministic() {
        let block = make_test_block(5, Hash::from_data(b"prev"));
        let hash1 = block.hash;
        let bytes = block.to_canonical_bytes();
        let block2 = Block::from_canonical_bytes(&bytes).unwrap();
        assert_eq!(hash1, block2.hash);
    }

    #[test]
    fn test_block_invalid_bytes() {
        assert!(Block::from_canonical_bytes(&[0u8; 10]).is_none());
    }
}
