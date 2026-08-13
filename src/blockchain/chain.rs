use crate::blockchain::block::Block;
use crate::blockchain::transaction::{Payload, Transaction};
use crate::blockchain::validation;
use crate::crypto::hashing::Hash;
use crate::crypto::signatures::SecretKey;
use crate::crypto::Address;
use crate::state::{ChainStorage, State};
use std::path::PathBuf;

pub const CHAIN_ID: u64 = 1;
pub const BLOCK_INTERVAL: u64 = 6;
pub const INITIAL_BALANCE: u64 = 1_000_000_000;
pub const DATA_DIR: &str = ".minara";
pub const DB_FILE: &str = "minara.db";

#[cfg(feature = "wasm")]
#[link(wasm_import_module = "minara")]
extern "C" {
    fn minara_js_now() -> u64;
}

#[cfg(not(feature = "wasm"))]
pub(crate) fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `wasm32-unknown-unknown` has no wall clock; the host page supplies the
/// unix timestamp through the `minara` import `minara_js_now`.
#[cfg(feature = "wasm")]
pub(crate) fn now_secs() -> u64 {
    unsafe { minara_js_now() }
}

pub struct Chain {
    pub state: State,
    pub storage: Box<dyn ChainStorage>,
    pub height: u64,
    pub tip_hash: Hash,
    pub validators: Vec<Address>,
    chain_id: u64,
    tx_results: Vec<TxResult>,
}

#[derive(Debug, Clone)]
pub struct TxResult {
    pub tx_hash: Hash,
    pub status: i64,
    pub gas_used: u64,
    pub data: Vec<u8>,
    pub events: Vec<(Address, Vec<u8>)>,
}

impl Chain {
    /// Open the chain backed by the native SQLite database in the data dir.
    #[cfg(feature = "native")]
    pub fn open() -> Result<Self, Box<dyn std::error::Error>> {
        let data_dir = data_dir();
        std::fs::create_dir_all(&data_dir)?;
        let db_path = data_dir.join(DB_FILE);
        let storage = crate::state::SqliteStorage::open(&db_path)?;
        Self::from_storage(Box::new(storage))
    }

    /// Build a chain on top of any storage backend (native SQLite or the wasm
    /// sqlite-wasm bridge). Used by the browser node.
    pub fn from_storage(
        storage: Box<dyn ChainStorage>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let state = storage.load_state().unwrap_or_default();
        let height = storage.get_latest_height()?.unwrap_or(0);
        let tip_hash = if height == 0 {
            Hash::zero()
        } else {
            storage
                .get_block_by_height(height)?
                .map(|b| b.hash)
                .unwrap_or(Hash::zero())
        };

        let validators = state
            .accounts()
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
            tx_results: Vec::new(),
        })
    }

    pub fn apply_transaction(
        &mut self,
        tx: &Transaction,
    ) -> Result<(), Box<dyn std::error::Error>> {
        validation::validate_transaction(tx, &self.state, self.chain_id)?;

        self.state.snapshot();

        match &tx.payload {
            Payload::Transfer { to, amount } => {
                let sender_balance = self.state.get_balance(&tx.sender);
                self.state.set_balance(
                    &tx.sender,
                    sender_balance - amount - tx.gas_limit * tx.gas_price,
                );
                let to_balance = self.state.get_balance(to);
                self.state.set_balance(to, to_balance + amount);
                self.state.set_nonce(&tx.sender, tx.nonce + 1);
                self.tx_results.push(TxResult {
                    tx_hash: tx.hash(),
                    status: 1,
                    gas_used: 0,
                    data: Vec::new(),
                    events: Vec::new(),
                });
            }
            Payload::ContractDeploy { bytecode } => {
                let sender_balance = self.state.get_balance(&tx.sender);
                self.state
                    .set_balance(&tx.sender, sender_balance - tx.gas_limit * tx.gas_price);
                self.state.set_nonce(&tx.sender, tx.nonce + 1);

                let contract_addr = derive_contract_address(&tx.sender, tx.nonce);
                self.state.set_code(&contract_addr, bytecode);
                self.state
                    .set_storage(&contract_addr, b"_deployer", tx.sender.as_bytes().to_vec());
                self.state
                    .set_storage(&contract_addr, b"_nonce", tx.nonce.to_le_bytes().to_vec());
                self.tx_results.push(TxResult {
                    tx_hash: tx.hash(),
                    status: 1,
                    gas_used: 0,
                    data: Vec::new(),
                    events: Vec::new(),
                });
            }
            Payload::ContractCall {
                contract,
                method,
                args,
            } => {
                let sender_balance = self.state.get_balance(&tx.sender);
                self.state
                    .set_balance(&tx.sender, sender_balance - tx.gas_limit * tx.gas_price);
                self.state.set_nonce(&tx.sender, tx.nonce + 1);

                let code_hash = self.state.get_code_hash(contract);
                if code_hash == Hash::zero() {
                    self.state.rollback();
                    return Err("Contract not found".into());
                }

                let result = crate::vm::execute_contract(
                    contract,
                    &tx.sender,
                    method,
                    args,
                    &mut self.state,
                    tx.gas_limit,
                );
                match result {
                    Ok(res) => {
                        let events = res
                            .events
                            .iter()
                            .map(|e| (*contract, e.clone()))
                            .collect::<Vec<_>>();
                        self.tx_results.push(TxResult {
                            tx_hash: tx.hash(),
                            status: 1,
                            gas_used: res.gas_used,
                            data: res.data,
                            events,
                        });
                    }
                    Err(e) => {
                        self.state.rollback();
                        return Err(e);
                    }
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
        let timestamp = now_secs();

        let block = Block::new(
            self.height + 1,
            self.tip_hash,
            state_root,
            transactions,
            timestamp,
            validator,
            secret,
        );

        self.storage.commit_block(&block, &self.state)?;

        for tx in &block.transactions {
            if let Some(result) = self.tx_results.iter().find(|r| r.tx_hash == tx.hash()) {
                self.storage.save_receipt(
                    &result.tx_hash,
                    block.header.height,
                    result.status,
                    result.gas_used,
                    &result.data,
                )?;
                if !result.events.is_empty() {
                    self.storage.save_events(
                        &result.tx_hash,
                        block.header.height,
                        &result.events,
                    )?;
                }
            }
        }
        self.tx_results.clear();

        self.height = block.header.height;
        self.tip_hash = block.hash;

        Ok(block)
    }

    pub fn take_last_result(&mut self) -> Option<TxResult> {
        self.tx_results.last().cloned()
    }

    pub fn get_block(&self, height: u64) -> Result<Option<Block>, Box<dyn std::error::Error>> {
        Ok(self.storage.get_block_by_height(height)?)
    }

    pub fn get_transaction(
        &self,
        hash: &Hash,
    ) -> Result<Option<Transaction>, Box<dyn std::error::Error>> {
        Ok(self.storage.get_transaction(hash)?)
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

pub fn derive_contract_address(deployer: &Address, nonce: u64) -> Address {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"minara:contract:");
    hasher.update(deployer.as_bytes());
    hasher.update(&nonce.to_le_bytes());
    let result = hasher.finalize();
    let mut addr = [0u8; 20];
    addr.copy_from_slice(&result.as_bytes()[..20]);
    Address::from_bytes(&addr).expect("20 bytes is a valid address")
}

pub fn data_dir() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(DATA_DIR)
}

/// Create the genesis block and initial validator balance on any storage
/// backend. Shared by the native `init_genesis` and the browser node.
pub fn bootstrap(
    storage: &mut dyn ChainStorage,
    secret: &SecretKey,
) -> Result<(), Box<dyn std::error::Error>> {
    if storage.get_latest_height()?.unwrap_or(0) > 0 {
        return Err("Chain already initialized".into());
    }

    let validator = Address::from_public_key(&secret.public_key());

    let mut state = State::new();
    state.set_balance(&validator, INITIAL_BALANCE);

    let timestamp = now_secs();

    let block = Block::genesis(validator, secret, timestamp);
    storage.commit_block(&block, &state)?;

    Ok(())
}

#[cfg(feature = "native")]
pub fn init_genesis() -> Result<(), Box<dyn std::error::Error>> {
    let data_dir = data_dir();
    if data_dir.join(DB_FILE).exists() {
        return Err("Blockchain already initialized".into());
    }

    let secret = SecretKey::generate();
    let validator = Address::from_public_key(&secret.public_key());
    let db_path = data_dir.join(DB_FILE);
    let mut storage = crate::state::SqliteStorage::open(&db_path)?;

    bootstrap(&mut storage, &secret)?;

    println!("Genesis block created.");
    println!("Validator address: {}", validator);
    println!("Private key: {}", secret.to_hex());
    println!("Chain ID: {}", CHAIN_ID);

    let key_file = data_dir.join("validator.key");
    std::fs::write(&key_file, secret.to_hex())?;

    Ok(())
}

#[cfg(feature = "native")]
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
                println!(
                    "    Tx {}: {} -> {} ({:?})",
                    i, tx.sender, tx.hash, tx.payload
                );
            }
        }
        None => {
            println!("Block #{} not found", height);
        }
    }
    Ok(())
}

#[cfg(feature = "native")]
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
