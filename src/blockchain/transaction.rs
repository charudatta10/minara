use crate::crypto::hashing::Hash;
use crate::crypto::signatures::{PublicKey, Signature};
use crate::crypto::Address;
use serde::{Deserialize, Serialize};

pub const TX_VERSION: u8 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Payload {
    Transfer {
        to: Address,
        amount: u64,
    },
    ContractDeploy {
        bytecode: Vec<u8>,
    },
    ContractCall {
        contract: Address,
        method: String,
        args: Vec<Vec<u8>>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transaction {
    pub version: u8,
    pub sender: Address,
    pub pubkey: PublicKey,
    pub nonce: u64,
    pub gas_limit: u64,
    pub gas_price: u64,
    pub payload: Payload,
    pub signature: Signature,
    pub hash: Hash,
}

impl Transaction {
    pub fn new(
        sender: Address,
        nonce: u64,
        gas_limit: u64,
        gas_price: u64,
        payload: Payload,
        secret: &crate::crypto::signatures::SecretKey,
    ) -> Self {
        let pubkey = secret.public_key();
        let mut tx = Transaction {
            version: TX_VERSION,
            sender,
            pubkey,
            nonce,
            gas_limit,
            gas_price,
            payload: payload.clone(),
            signature: Signature([0u8; 64]),
            hash: Hash::zero(),
        };
        let msg = tx.signing_data();
        tx.signature = secret.sign(&msg);
        tx.hash = Hash::from_data(&tx.to_canonical_bytes());
        tx
    }

    pub fn signing_data(&self) -> Vec<u8> {
        let mut data = Vec::new();
        data.push(self.version);
        data.extend_from_slice(self.sender.as_bytes());
        data.extend_from_slice(self.pubkey.as_bytes());
        data.extend_from_slice(&self.nonce.to_le_bytes());
        data.extend_from_slice(&self.gas_limit.to_le_bytes());
        data.extend_from_slice(&self.gas_price.to_le_bytes());
        match &self.payload {
            Payload::Transfer { to, amount } => {
                data.push(0);
                data.extend_from_slice(to.as_bytes());
                data.extend_from_slice(&amount.to_le_bytes());
            }
            Payload::ContractDeploy { bytecode } => {
                data.push(1);
                data.extend_from_slice(&(bytecode.len() as u32).to_le_bytes());
                data.extend_from_slice(bytecode);
            }
            Payload::ContractCall {
                contract,
                method,
                args,
            } => {
                data.push(2);
                data.extend_from_slice(contract.as_bytes());
                let method_bytes = method.as_bytes();
                data.extend_from_slice(&(method_bytes.len() as u32).to_le_bytes());
                data.extend_from_slice(method_bytes);
                data.extend_from_slice(&(args.len() as u32).to_le_bytes());
                for arg in args {
                    data.extend_from_slice(&(arg.len() as u32).to_le_bytes());
                    data.extend_from_slice(arg);
                }
            }
        }
        data
    }

    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut data = Vec::new();
        data.push(self.version);
        data.extend_from_slice(self.sender.as_bytes());
        data.extend_from_slice(self.pubkey.as_bytes());
        data.extend_from_slice(&self.nonce.to_le_bytes());
        data.extend_from_slice(&self.gas_limit.to_le_bytes());
        data.extend_from_slice(&self.gas_price.to_le_bytes());
        match &self.payload {
            Payload::Transfer { to, amount } => {
                data.push(0);
                data.extend_from_slice(to.as_bytes());
                data.extend_from_slice(&amount.to_le_bytes());
            }
            Payload::ContractDeploy { bytecode } => {
                data.push(1);
                data.extend_from_slice(&(bytecode.len() as u32).to_le_bytes());
                data.extend_from_slice(bytecode);
            }
            Payload::ContractCall {
                contract,
                method,
                args,
            } => {
                data.push(2);
                data.extend_from_slice(contract.as_bytes());
                let method_bytes = method.as_bytes();
                data.extend_from_slice(&(method_bytes.len() as u32).to_le_bytes());
                data.extend_from_slice(method_bytes);
                data.extend_from_slice(&(args.len() as u32).to_le_bytes());
                for arg in args {
                    data.extend_from_slice(&(arg.len() as u32).to_le_bytes());
                    data.extend_from_slice(arg);
                }
            }
        }
        data.extend_from_slice(self.signature.as_bytes());
        data
    }

    pub fn from_canonical_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 1 + 20 + 32 + 8 + 8 + 8 + 1 + 1 + 64 {
            return None;
        }
        let mut pos = 0;

        let version = bytes[pos];
        pos += 1;

        let sender = Address::from_bytes(&bytes[pos..pos + 20])?;
        pos += 20;

        let pubkey = PublicKey::from_bytes(bytes[pos..pos + 32].try_into().ok()?);
        pos += 32;

        let nonce = u64::from_le_bytes(bytes[pos..pos + 8].try_into().ok()?);
        pos += 8;

        let gas_limit = u64::from_le_bytes(bytes[pos..pos + 8].try_into().ok()?);
        pos += 8;

        let gas_price = u64::from_le_bytes(bytes[pos..pos + 8].try_into().ok()?);
        pos += 8;

        let payload_type = bytes[pos];
        pos += 1;

        let payload = match payload_type {
            0 => {
                let to = Address::from_bytes(&bytes[pos..pos + 20])?;
                pos += 20;
                let amount = u64::from_le_bytes(bytes[pos..pos + 8].try_into().ok()?);
                pos += 8;
                Payload::Transfer { to, amount }
            }
            1 => {
                let len = u32::from_le_bytes(bytes[pos..pos + 4].try_into().ok()?);
                pos += 4;
                if pos + len as usize > bytes.len() {
                    return None;
                }
                let bytecode = bytes[pos..pos + len as usize].to_vec();
                pos += len as usize;
                Payload::ContractDeploy { bytecode }
            }
            2 => {
                let contract = Address::from_bytes(&bytes[pos..pos + 20])?;
                pos += 20;
                let method_len = u32::from_le_bytes(bytes[pos..pos + 4].try_into().ok()?);
                pos += 4;
                if pos + method_len as usize > bytes.len() {
                    return None;
                }
                let method =
                    String::from_utf8(bytes[pos..pos + method_len as usize].to_vec()).ok()?;
                pos += method_len as usize;
                let args_count = u32::from_le_bytes(bytes[pos..pos + 4].try_into().ok()?);
                pos += 4;
                let mut args = Vec::new();
                for _ in 0..args_count {
                    let arg_len = u32::from_le_bytes(bytes[pos..pos + 4].try_into().ok()?);
                    pos += 4;
                    if pos + arg_len as usize > bytes.len() {
                        return None;
                    }
                    args.push(bytes[pos..pos + arg_len as usize].to_vec());
                    pos += arg_len as usize;
                }
                Payload::ContractCall {
                    contract,
                    method,
                    args,
                }
            }
            _ => return None,
        };

        if bytes.len() < pos + 64 {
            return None;
        }
        let sig_bytes: [u8; 64] = bytes[pos..pos + 64].try_into().ok()?;
        let signature = Signature(sig_bytes);

        let mut tx = Transaction {
            version,
            sender,
            pubkey,
            nonce,
            gas_limit,
            gas_price,
            payload,
            signature,
            hash: Hash::zero(),
        };
        tx.hash = Hash::from_data(&tx.to_canonical_bytes());
        Some(tx)
    }

    pub fn hash(&self) -> Hash {
        self.hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::signatures::SecretKey;

    fn make_test_tx() -> Transaction {
        let secret = SecretKey::generate();
        let sender = Address::from_public_key(&secret.public_key());
        Transaction::new(
            sender,
            0,
            21000,
            1,
            Payload::Transfer {
                to: Address::from_hex("0000000000000000000000000000000000000001").unwrap(),
                amount: 100,
            },
            &secret,
        )
    }

    #[test]
    fn test_tx_creation() {
        let tx = make_test_tx();
        assert_eq!(tx.version, TX_VERSION);
        assert_eq!(tx.nonce, 0);
        assert_eq!(tx.gas_limit, 21000);
    }

    #[test]
    fn test_tx_serialization_roundtrip() {
        let tx = make_test_tx();
        let bytes = tx.to_canonical_bytes();
        let tx2 = Transaction::from_canonical_bytes(&bytes).unwrap();
        assert_eq!(tx.hash, tx2.hash);
        assert_eq!(tx.sender, tx2.sender);
        assert_eq!(tx.nonce, tx2.nonce);
    }

    #[test]
    fn test_tx_signature_valid() {
        let secret = SecretKey::generate();
        let public = secret.public_key();
        let sender = Address::from_public_key(&public);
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
        assert_eq!(tx.sender, sender);
        assert!(tx.signature.verify(&public, &tx.signing_data()));
    }

    #[test]
    fn test_tx_invalid_bytes() {
        assert!(Transaction::from_canonical_bytes(&[0u8; 5]).is_none());
    }

    #[test]
    fn test_contract_deploy_tx() {
        let secret = SecretKey::generate();
        let sender = Address::from_public_key(&secret.public_key());
        let tx = Transaction::new(
            sender,
            0,
            100000,
            1,
            Payload::ContractDeploy {
                bytecode: vec![0x01, 0x02, 0x03],
            },
            &secret,
        );
        let bytes = tx.to_canonical_bytes();
        let tx2 = Transaction::from_canonical_bytes(&bytes).unwrap();
        if let Payload::ContractDeploy { bytecode } = &tx2.payload {
            assert_eq!(bytecode, &vec![0x01, 0x02, 0x03]);
        } else {
            panic!("Wrong payload type");
        }
    }

    #[test]
    fn test_contract_call_tx() {
        let secret = SecretKey::generate();
        let sender = Address::from_public_key(&secret.public_key());
        let tx = Transaction::new(
            sender,
            0,
            50000,
            1,
            Payload::ContractCall {
                contract: Address::from_hex("0000000000000000000000000000000000000001").unwrap(),
                method: "increment".to_string(),
                args: vec![],
            },
            &secret,
        );
        let bytes = tx.to_canonical_bytes();
        let tx2 = Transaction::from_canonical_bytes(&bytes).unwrap();
        if let Payload::ContractCall { method, .. } = &tx2.payload {
            assert_eq!(method, "increment");
        } else {
            panic!("Wrong payload type");
        }
    }
}
