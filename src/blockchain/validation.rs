use crate::blockchain::block::{Block, MAX_TRANSACTIONS_PER_BLOCK};
use crate::blockchain::transaction::{Payload, Transaction};
use crate::crypto::Address;
use crate::state::State;

pub const MAX_GAS_LIMIT: u64 = 30_000_000;
pub const MIN_GAS_LIMIT: u64 = 21_000;
pub const MAX_TX_SIZE: usize = 65_536;

#[derive(Debug)]
pub enum ValidationError {
    InvalidSignature,
    InvalidNonce { expected: u64, got: u64 },
    InsufficientBalance { required: u64, available: u64 },
    GasLimitExceeded,
    GasPriceZero,
    InvalidPayload,
    BlockTooLarge,
    TooManyTransactions,
    InvalidBlockHash,
    InvalidTransactionRoot,
    InvalidTimestamp,
    InvalidHeight,
    InvalidPreviousHash,
    InvalidValidator,
    TransactionTooLarge,
    InvalidTransactionSignature,
    ContractDeployTooLarge,
}

impl std::error::Error for ValidationError {}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ValidationError::InvalidSignature => write!(f, "Invalid signature"),
            ValidationError::InvalidNonce { expected, got } => {
                write!(f, "Invalid nonce: expected {}, got {}", expected, got)
            }
            ValidationError::InsufficientBalance {
                required,
                available,
            } => {
                write!(
                    f,
                    "Insufficient balance: required {}, available {}",
                    required, available
                )
            }
            ValidationError::GasLimitExceeded => write!(f, "Gas limit exceeded"),
            ValidationError::GasPriceZero => write!(f, "Gas price must be > 0"),
            ValidationError::InvalidPayload => write!(f, "Invalid payload"),
            ValidationError::BlockTooLarge => write!(f, "Block too large"),
            ValidationError::TooManyTransactions => write!(f, "Too many transactions"),
            ValidationError::InvalidBlockHash => write!(f, "Invalid block hash"),
            ValidationError::InvalidTransactionRoot => write!(f, "Invalid transaction root"),
            ValidationError::InvalidTimestamp => write!(f, "Invalid timestamp"),
            ValidationError::InvalidHeight => write!(f, "Invalid height"),
            ValidationError::InvalidPreviousHash => write!(f, "Invalid previous hash"),
            ValidationError::InvalidValidator => write!(f, "Invalid validator"),
            ValidationError::TransactionTooLarge => write!(f, "Transaction too large"),
            ValidationError::InvalidTransactionSignature => {
                write!(f, "Invalid transaction signature")
            }
            ValidationError::ContractDeployTooLarge => {
                write!(f, "Contract deploy bytecode too large")
            }
        }
    }
}

pub fn validate_transaction(
    tx: &Transaction,
    state: &State,
    _chain_id: u64,
) -> Result<(), ValidationError> {
    if tx.gas_limit < MIN_GAS_LIMIT {
        return Err(ValidationError::GasLimitExceeded);
    }
    if tx.gas_limit > MAX_GAS_LIMIT {
        return Err(ValidationError::GasLimitExceeded);
    }
    if tx.gas_price == 0 {
        return Err(ValidationError::GasPriceZero);
    }

    let tx_bytes = tx.to_canonical_bytes();
    if tx_bytes.len() > MAX_TX_SIZE {
        return Err(ValidationError::TransactionTooLarge);
    }

    let account = state.get_account(&tx.sender);
    let expected_nonce = account.map(|a| a.nonce).unwrap_or(0);
    if tx.nonce != expected_nonce {
        return Err(ValidationError::InvalidNonce {
            expected: expected_nonce,
            got: tx.nonce,
        });
    }

    let balance = account.map(|a| a.balance).unwrap_or(0);
    let cost = tx.gas_limit.saturating_mul(tx.gas_price);
    match &tx.payload {
        Payload::Transfer { amount, .. } => {
            let total = cost.saturating_add(*amount);
            if balance < total {
                return Err(ValidationError::InsufficientBalance {
                    required: total,
                    available: balance,
                });
            }
        }
        Payload::ContractDeploy { bytecode } => {
            if bytecode.len() > 65536 {
                return Err(ValidationError::ContractDeployTooLarge);
            }
            if balance < cost {
                return Err(ValidationError::InsufficientBalance {
                    required: cost,
                    available: balance,
                });
            }
        }
        Payload::ContractCall { .. } => {
            if balance < cost {
                return Err(ValidationError::InsufficientBalance {
                    required: cost,
                    available: balance,
                });
            }
        }
    }

    if !tx.signature.verify(&tx.pubkey, &tx.signing_data()) {
        return Err(ValidationError::InvalidTransactionSignature);
    }

    Ok(())
}

pub fn validate_block(
    block: &Block,
    expected_height: u64,
    expected_previous_hash: &crate::crypto::hashing::Hash,
    validators: &[Address],
) -> Result<(), ValidationError> {
    if block.header.version != crate::blockchain::block::BLOCK_VERSION {
        return Err(ValidationError::InvalidBlockHash);
    }

    if block.header.height != expected_height {
        return Err(ValidationError::InvalidHeight);
    }

    if block.header.previous_hash != *expected_previous_hash {
        return Err(ValidationError::InvalidPreviousHash);
    }

    if !validators.contains(&block.header.validator) {
        return Err(ValidationError::InvalidValidator);
    }

    if block.transactions.len() > MAX_TRANSACTIONS_PER_BLOCK {
        return Err(ValidationError::TooManyTransactions);
    }

    let recomputed_hash = crate::crypto::hashing::Hash::from_data(&block.to_canonical_bytes());
    if block.hash != recomputed_hash {
        return Err(ValidationError::InvalidBlockHash);
    }

    let recomputed_root = crate::blockchain::block::compute_transaction_root(&block.transactions);
    if block.header.transaction_root != recomputed_root {
        return Err(ValidationError::InvalidTransactionRoot);
    }

    if block.header.timestamp == 0 {
        return Err(ValidationError::InvalidTimestamp);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blockchain::transaction::{Payload, Transaction};
    use crate::crypto::signatures::SecretKey;
    use crate::state::State;

    #[test]
    fn test_validate_valid_transaction() {
        let mut state = State::new();
        let secret = SecretKey::generate();
        let sender = Address::from_public_key(&secret.public_key());
        state.set_balance(&sender, 1_000_000);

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

        assert!(validate_transaction(&tx, &state, 1).is_ok());
    }

    #[test]
    fn test_validate_insufficient_balance() {
        let state = State::new();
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

        assert!(matches!(
            validate_transaction(&tx, &state, 1),
            Err(ValidationError::InsufficientBalance { .. })
        ));
    }

    #[test]
    fn test_validate_invalid_nonce() {
        let mut state = State::new();
        let secret = SecretKey::generate();
        let sender = Address::from_public_key(&secret.public_key());
        state.set_balance(&sender, 1_000_000);
        state.set_nonce(&sender, 5);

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

        assert!(matches!(
            validate_transaction(&tx, &state, 1),
            Err(ValidationError::InvalidNonce { .. })
        ));
    }

    #[test]
    fn test_validate_gas_price_zero() {
        let mut state = State::new();
        let secret = SecretKey::generate();
        let sender = Address::from_public_key(&secret.public_key());
        state.set_balance(&sender, 1_000_000);

        let tx = Transaction::new(
            sender,
            0,
            21000,
            0,
            Payload::Transfer {
                to: Address::from_hex("0000000000000000000000000000000000000001").unwrap(),
                amount: 100,
            },
            &secret,
        );

        assert!(matches!(
            validate_transaction(&tx, &state, 1),
            Err(ValidationError::GasPriceZero)
        ));
    }
}
