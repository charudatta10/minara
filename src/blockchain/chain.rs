use crate::blockchain::block::Block;
use crate::blockchain::transaction::{Payload, Transaction};
use crate::blockchain::validation;
use crate::crypto::hashing::Hash;
use crate::crypto::signatures::SecretKey;
use crate::crypto::Address;
use crate::state::{Account, PersistentStorage, State};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const CHAIN_ID: u64 = 1;
pub const BLOCK_INTERVAL: u64 = 6;
pub const INITIAL_BALANCE: u64 = 1_000_000_000;
pub const DATA_DIR: &str = ".microchain";

pub struct Chain {
    pub state: State,
    pub storage: PersistentStorage,
    pub height: u64,
    pub tip_hash: Hash,
    pub validators: Vec<Address>,
    chain_id: u64,
}

impl Chain {
    pub fn open() -> Result<Self, Box<dyn std::error::Error>> {
        let data_dir = data_dir();
        std::fs::create_dir_all(&data_dir)?;
        let storage = PersistentStorage::open(&data_dir)?;

        let accounts = storage.load_state().unwrap_or_default();
        let mut state = State::new();
        for (addr, account) in &accounts {
            state.set_balance(addr, account.balance);
            state.set_nonce(addr, account.nonce);
            if account.is_contract() {
                state.set_code(addr, &[]);
            }
        }

        let height = storage.get_latest_height()?.unwrap_or(0);
        let tip_hash = if height == 0 {
            Hash::zero()
        } else {
            storage.get_block_by_height(height)?.map(|b| b.hash).unwrap_or(Hash::zero())
        };

        let validators = accounts
            .keys()
            .filter(|a| state.get_balance(a) > 0)
            .copied()
            .collect::<Vec<_>>();

        Ok(Chain {
            state,
            storage,
            height,
            tip_hash,
            validators,
            chain_id: CHAIN_ID,
        })
    }

    pub fn apply_transaction(&mut self, tx: &Transaction) -> Result<(), Box<dyn std::error::Error>> {
        validation::validate_transaction(tx, &self.state, self.chain_id)?;

        self.state.snapshot();

        match &tx.payload {
            Payload::Transfer { to, amount } => {
                let sender_balance = self.state.get_balance(&tx.sender);
                self.state.set_balance(&tx.sender, sender_balance - amount - tx.gas_limit * tx.gas_price);
                let to_balance = self.state.get_balance(to);
                self.state.set_balance(to, to_balance + amount);
                self.state.set_nonce(&tx.sender, tx.nonce + 1);
            }
            Payload::ContractDeploy { bytecode } => {
                let sender_balance = self.state.get_balance(&tx.sender);
                self.state.set_balance(&tx.sender, sender_balance - tx.gas_limit * tx.gas_price);
                self.state.set_nonce(&tx.sender, tx.nonce + 1);

                let contract_addr = Address::from_public_key(&crate::crypto::signatures::SecretKey::generate().public_key());
                self.state.set_code(&contract_addr, bytecode);
                self.state.set_storage(&contract_addr, b"_deployer", tx.sender.as_bytes().to_vec());
            }
            Payload::ContractCall { contract, method, args } => {
                let sender_balance = self.state.get_balance(&tx.sender);
                self.state.set_balance(&tx.sender, sender_balance - tx.gas_limit * tx.gas_price);
                self.state.set_nonce(&tx.sender, tx.nonce + 1);

                let code_hash = self.state.get_code_hash(contract);
                if code_hash == Hash::zero() {
                    self.state.rollback();
                    return Err("Contract not found".into());
                }

                if let Err(e) = crate::vm::execute_contract(
                    contract,
                    &tx.sender,
                    method,
                    args,
                    &mut self.state,
                    tx.gas_limit,
                ) {
                    self.state.rollback();
                    return Err(e);
                }
            }
        }

        self.state.clear_snapshot();
        Ok(())
    }

    pub fn produce_block(
        &mut self,
        transactions: Vec<Transaction>,
        secret: &SecretKey,
    ) -> Result<Block, Box<dyn std::error::Error>> {
        let validator = Address::from_public_key(&secret.public_key());
        let state_root = self.state.compute_state_root();
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs();

        let block = Block::new(
            self.height + 1,
            self.tip_hash,
            state_root,
            transactions,
            timestamp,
            validator,
            secret,
        );

        self.storage.append_block(&block, &[])?;
        self.height = block.header.height;
        self.tip_hash = block.hash;

        self.storage.save_state(self.state.accounts())?;

        Ok(block)
    }

    pub fn get_block(&self, height: u64) -> Result<Option<Block>, Box<dyn std::error::Error>> {
        Ok(self.storage.get_block_by_height(height)?)
    }

    pub fn get_transaction(&self, hash: &Hash) -> Result<Option<Transaction>, Box<dyn std::error::Error>> {
        let mut current_height = self.height;
        while current_height > 0 {
            if let Some(block) = self.storage.get_block_by_height(current_height)? {
                for tx in &block.transactions {
                    if tx.hash() == *hash {
                        return Ok(Some(tx.clone()));
                    }
                }
                if block.header.height == 0 {
                    break;
                }
                current_height -= 1;
            } else {
                break;
            }
        }
        Ok(None)
    }

    pub fn status(&self) -> ChainStatus {
        ChainStatus {
            chain_id: self.chain_id,
            height: self.height,
            tip_hash: self.tip_hash,
            validators: self.validators.len(),
            accounts: self.state.accounts().len() as u64,
        }
    }
}

#[derive(Debug)]
pub struct ChainStatus {
    pub chain_id: u64,
    pub height: u64,
    pub tip_hash: Hash,
    pub validators: usize,
    pub accounts: u64,
}

pub fn data_dir() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(DATA_DIR)
}

pub fn init_genesis() -> Result<(), Box<dyn std::error::Error>> {
    let data_dir = data_dir();
    if data_dir.join("blocks.dat").exists() {
        return Err("Blockchain already initialized".into());
    }

    let secret = SecretKey::generate();
    let validator = Address::from_public_key(&secret.public_key());
    let storage = PersistentStorage::open(&data_dir)?;

    let mut accounts = BTreeMap::new();
    accounts.insert(
        validator,
        Account {
            address: validator,
            nonce: 0,
            balance: INITIAL_BALANCE,
            code_hash: Hash::zero(),
            storage_root: Hash::zero(),
        },
    );

    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();

    let block = Block::genesis(validator, &secret, timestamp);
    storage.append_block(&block, &[])?;
    storage.save_state(&accounts)?;

    println!("Genesis block created.");
    println!("Validator address: {}", validator);
    println!("Private key: {}", secret.to_hex());
    println!("Chain ID: {}", CHAIN_ID);

    let key_file = data_dir.join("validator.key");
    std::fs::write(&key_file, secret.to_hex())?;

    Ok(())
}

pub fn show_block(height: u64) -> Result<(), Box<dyn std::error::Error>> {
    let chain = Chain::open()?;
    match chain.get_block(height)? {
        Some(block) => {
            println!("Block #{}", block.header.height);
            println!("  Hash: {}", block.hash);
            println!("  Previous: {}", block.header.previous_hash);
            println!("  State Root: {}", block.header.state_root);
            println!("  Tx Root: {}", block.header.transaction_root);
            println!("  Timestamp: {}", block.header.timestamp);
            println!("  Validator: {}", block.header.validator);
            println!("  Transactions: {}", block.transactions.len());
            for (i, tx) in block.transactions.iter().enumerate() {
                println!("    Tx {}: {} -> {} ({:?})", i, tx.sender, tx.hash, tx.payload);
            }
        }
        None => {
            println!("Block #{} not found", height);
        }
    }
    Ok(())
}

pub fn show_tx(hash_str: &str) -> Result<(), Box<dyn std::error::Error>> {
    let hash = Hash::from_hex(hash_str).ok_or("Invalid transaction hash")?;
    let chain = Chain::open()?;
    match chain.get_transaction(&hash)? {
        Some(tx) => {
            println!("Transaction {}", tx.hash);
            println!("  Sender: {}", tx.sender);
            println!("  Nonce: {}", tx.nonce);
            println!("  Gas Limit: {}", tx.gas_limit);
            println!("  Gas Price: {}", tx.gas_price);
            println!("  Payload: {:?}", tx.payload);
        }
        None => {
            println!("Transaction not found");
        }
    }
    Ok(())
}
