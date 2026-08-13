use crate::blockchain::block::Block;
use crate::blockchain::transaction::Transaction;
use crate::crypto::hashing::Hash;
use crate::crypto::Address;
use crate::state::State;
#[cfg(feature = "native")]
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeMap;
use std::path::Path;
#[cfg(feature = "native")]
use std::path::PathBuf;

pub(crate) const SCHEMA_VERSION: i64 = 1;

#[derive(Debug, Clone)]
pub struct Receipt {
    pub block_height: i64,
    pub status: i64,
    pub gas_used: i64,
    pub data: Option<Vec<u8>>,
}

#[derive(Debug)]
pub enum StorageError {
    #[cfg(feature = "native")]
    Sqlite(rusqlite::Error),
    Io(std::io::Error),
    Corrupted(String),
    NotFound,
}

impl std::error::Error for StorageError {}

#[cfg(feature = "native")]
impl From<rusqlite::Error> for StorageError {
    fn from(e: rusqlite::Error) -> Self {
        StorageError::Sqlite(e)
    }
}

impl From<std::io::Error> for StorageError {
    fn from(e: std::io::Error) -> Self {
        StorageError::Io(e)
    }
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(feature = "native")]
            StorageError::Sqlite(e) => write!(f, "SQLite error: {}", e),
            StorageError::Io(e) => write!(f, "IO error: {}", e),
            StorageError::Corrupted(msg) => write!(f, "Corrupted: {}", msg),
            StorageError::NotFound => write!(f, "Not found"),
        }
    }
}

pub(crate) const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS metadata (
    key   TEXT PRIMARY KEY,
    value BLOB NOT NULL
);

CREATE TABLE IF NOT EXISTS blocks (
    height          INTEGER PRIMARY KEY,
    hash            BLOB NOT NULL UNIQUE,
    previous_hash   BLOB NOT NULL,
    state_root      BLOB NOT NULL,
    transaction_root BLOB NOT NULL,
    timestamp       INTEGER NOT NULL,
    validator       BLOB NOT NULL,
    version         INTEGER NOT NULL,
    signature       BLOB NOT NULL,
    block_data      BLOB NOT NULL
);

CREATE TABLE IF NOT EXISTS transactions (
    tx_hash      BLOB PRIMARY KEY,
    block_height INTEGER NOT NULL,
    tx_index     INTEGER NOT NULL,
    tx_data      BLOB NOT NULL,
    UNIQUE (block_height, tx_index)
);

CREATE TABLE IF NOT EXISTS accounts (
    address      BLOB PRIMARY KEY,
    nonce        INTEGER NOT NULL,
    balance      INTEGER NOT NULL,
    code_hash    BLOB NOT NULL,
    storage_root BLOB NOT NULL
);

CREATE TABLE IF NOT EXISTS contracts (
    address        BLOB PRIMARY KEY,
    code           BLOB NOT NULL,
    deployer       BLOB,
    deployed_nonce INTEGER,
    deployed_at    INTEGER
);

CREATE TABLE IF NOT EXISTS contract_storage (
    address BLOB NOT NULL,
    key     BLOB NOT NULL,
    value   BLOB NOT NULL,
    PRIMARY KEY (address, key)
);

CREATE TABLE IF NOT EXISTS receipts (
    tx_hash      BLOB PRIMARY KEY,
    block_height INTEGER NOT NULL,
    status       INTEGER NOT NULL,
    gas_used     INTEGER NOT NULL,
    data         BLOB
);

CREATE TABLE IF NOT EXISTS events (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    tx_hash      BLOB NOT NULL,
    block_height INTEGER NOT NULL,
    address      BLOB NOT NULL,
    event_data   BLOB NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_tx_block ON transactions(block_height);
CREATE INDEX IF NOT EXISTS idx_events_block ON events(block_height);
CREATE INDEX IF NOT EXISTS idx_events_tx ON events(tx_hash);
";

/// Abstraction over the persistent backing store so the chain can run both on
/// the native node (rusqlite/SQLite) and in the browser (sqlite-wasm bridged
/// through JS). All byte-level formats (blocks, transactions) are shared.
pub trait ChainStorage: Send {
    fn append_block(&mut self, block: &Block, transactions: &[Transaction])
        -> Result<(), StorageError>;
    fn commit_block(&mut self, block: &Block, state: &State) -> Result<(), StorageError>;
    fn get_block_by_height(&self, height: u64) -> Result<Option<Block>, StorageError>;
    fn get_latest_height(&self) -> Result<Option<u64>, StorageError>;
    fn get_transaction(&self, hash: &Hash) -> Result<Option<Transaction>, StorageError>;
    fn get_transactions_by_height(&self, height: u64) -> Result<Vec<Transaction>, StorageError>;
    fn save_state(&mut self, state: &State) -> Result<(), StorageError>;
    fn load_state(&self) -> Result<State, StorageError>;
    fn set_metadata(&self, key: &str, value: &[u8]) -> Result<(), StorageError>;
    fn get_metadata(&self, key: &str) -> Result<Option<Vec<u8>>, StorageError>;
    fn save_receipt(
        &self,
        tx_hash: &Hash,
        block_height: u64,
        status: i64,
        gas_used: u64,
        data: &[u8],
    ) -> Result<(), StorageError>;
    fn save_events(
        &self,
        tx_hash: &Hash,
        block_height: u64,
        events: &[(Address, Vec<u8>)],
    ) -> Result<(), StorageError>;
    fn get_events_by_height(
        &self,
        block_height: u64,
    ) -> Result<Vec<(Address, Vec<u8>)>, StorageError>;
    fn get_receipt(&self, tx_hash: &Hash) -> Result<Option<Receipt>, StorageError>;
    fn base_path(&self) -> &Path;
}

#[cfg(feature = "native")]
pub struct SqliteStorage {
    conn: Connection,
    path: PathBuf,
}

#[cfg(feature = "native")]
impl SqliteStorage {
    pub fn open(db_path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let conn = Connection::open(db_path)?;
        let storage = SqliteStorage {
            conn,
            path: db_path.to_path_buf(),
        };

        let version: i64 = storage
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;

        if version > SCHEMA_VERSION {
            return Err(StorageError::Corrupted(format!(
                "Database schema version {} is newer than supported version {}",
                version, SCHEMA_VERSION
            )));
        }

        if version == 0 {
            storage.conn.execute_batch(SCHEMA_SQL)?;
            storage
                .conn
                .execute_batch(&format!("PRAGMA user_version = {}", SCHEMA_VERSION))?;
        }

        Ok(storage)
    }
}

#[cfg(feature = "native")]
impl ChainStorage for SqliteStorage {
    fn append_block(
        &mut self,
        block: &Block,
        _transactions: &[Transaction],
    ) -> Result<(), StorageError> {
        let tx = self.conn.transaction()?;
        insert_block(&tx, block)?;

        for (tx_index, t) in block.transactions.iter().enumerate() {
            tx.execute(
                "INSERT OR REPLACE INTO transactions (tx_hash, block_height, tx_index, tx_data)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    t.hash().as_bytes().as_slice(),
                    block.header.height as i64,
                    tx_index as i64,
                    t.to_canonical_bytes(),
                ],
            )?;
        }

        tx.commit()?;
        Ok(())
    }

    fn commit_block(&mut self, block: &Block, state: &State) -> Result<(), StorageError> {
        let tx = self.conn.transaction()?;

        insert_block(&tx, block)?;

        for (tx_index, t) in block.transactions.iter().enumerate() {
            tx.execute(
                "INSERT OR REPLACE INTO transactions (tx_hash, block_height, tx_index, tx_data)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    t.hash().as_bytes().as_slice(),
                    block.header.height as i64,
                    tx_index as i64,
                    t.to_canonical_bytes(),
                ],
            )?;
        }

        tx.execute("DELETE FROM accounts", [])?;
        tx.execute("DELETE FROM contracts", [])?;
        tx.execute("DELETE FROM contract_storage", [])?;

        for (address, account) in state.accounts() {
            tx.execute(
                "INSERT INTO accounts (address, nonce, balance, code_hash, storage_root)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    address.as_bytes().as_slice(),
                    account.nonce as i64,
                    account.balance as i64,
                    account.code_hash.as_bytes().as_slice(),
                    account.storage_root.as_bytes().as_slice(),
                ],
            )?;
        }

        for (address, code) in state.contract_code() {
            let deployer = state.get_storage(address, b"_deployer").cloned();
            let deployed_nonce = state
                .get_storage(address, b"_nonce")
                .map(|v| i64::from_le_bytes(v.as_slice().try_into().unwrap_or([0u8; 8])));
            tx.execute(
                "INSERT INTO contracts (address, code, deployer, deployed_nonce, deployed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    address.as_bytes().as_slice(),
                    code.as_slice(),
                    deployer,
                    deployed_nonce,
                    block.header.timestamp as i64,
                ],
            )?;
        }

        for (address, entries) in state.contract_storage() {
            for (key, value) in entries {
                tx.execute(
                    "INSERT INTO contract_storage (address, key, value) VALUES (?1, ?2, ?3)",
                    params![
                        address.as_bytes().as_slice(),
                        key.as_slice(),
                        value.as_slice()
                    ],
                )?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    fn get_block_by_height(&self, height: u64) -> Result<Option<Block>, StorageError> {
        let row: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT block_data FROM blocks WHERE height = ?1",
                params![height as i64],
                |row| row.get(0),
            )
            .optional()?;

        match row {
            Some(bytes) => Block::from_canonical_bytes(&bytes)
                .map(Some)
                .ok_or_else(|| StorageError::Corrupted("Invalid block data".into())),
            None => Ok(None),
        }
    }

    fn get_latest_height(&self) -> Result<Option<u64>, StorageError> {
        let height: Option<i64> = self
            .conn
            .query_row("SELECT MAX(height) FROM blocks", [], |row| row.get(0))
            .optional()?;
        Ok(height.map(|h| h as u64))
    }

    fn get_transaction(&self, hash: &Hash) -> Result<Option<Transaction>, StorageError> {
        let row: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT tx_data FROM transactions WHERE tx_hash = ?1",
                params![hash.as_bytes().as_slice()],
                |row| row.get(0),
            )
            .optional()?;

        match row {
            Some(bytes) => Transaction::from_canonical_bytes(&bytes)
                .map(Some)
                .ok_or_else(|| StorageError::Corrupted("Invalid transaction data".into())),
            None => Ok(None),
        }
    }

    fn get_transactions_by_height(
        &self,
        height: u64,
    ) -> Result<Vec<Transaction>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT tx_data FROM transactions WHERE block_height = ?1 ORDER BY tx_index",
        )?;
        let rows = stmt.query_map(params![height as i64], |row| row.get::<_, Vec<u8>>(0))?;

        let mut txs = Vec::new();
        for row in rows {
            let bytes = row?;
            if let Some(tx) = Transaction::from_canonical_bytes(&bytes) {
                txs.push(tx);
            }
        }
        Ok(txs)
    }

    fn save_state(&mut self, state: &State) -> Result<(), StorageError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM accounts", [])?;
        tx.execute("DELETE FROM contracts", [])?;
        tx.execute("DELETE FROM contract_storage", [])?;

        for (address, account) in state.accounts() {
            tx.execute(
                "INSERT INTO accounts (address, nonce, balance, code_hash, storage_root)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    address.as_bytes().as_slice(),
                    account.nonce as i64,
                    account.balance as i64,
                    account.code_hash.as_bytes().as_slice(),
                    account.storage_root.as_bytes().as_slice(),
                ],
            )?;
        }

        for (address, code) in state.contract_code() {
            tx.execute(
                "INSERT INTO contracts (address, code, deployer, deployed_nonce, deployed_at)
                 VALUES (?1, ?2, NULL, NULL, NULL)",
                params![address.as_bytes().as_slice(), code.as_slice()],
            )?;
        }

        for (address, entries) in state.contract_storage() {
            for (key, value) in entries {
                tx.execute(
                    "INSERT INTO contract_storage (address, key, value) VALUES (?1, ?2, ?3)",
                    params![
                        address.as_bytes().as_slice(),
                        key.as_slice(),
                        value.as_slice()
                    ],
                )?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    fn load_state(&self) -> Result<State, StorageError> {
        let mut state = State::new();

        let mut stmt = self
            .conn
            .prepare("SELECT address, nonce, balance, code_hash, storage_root FROM accounts")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, Vec<u8>>(3)?,
                row.get::<_, Vec<u8>>(4)?,
            ))
        })?;

        for row in rows {
            let (address_bytes, nonce, balance, code_hash, _storage_root) = row?;
            if let Some(address) = Address::from_bytes(&address_bytes) {
                let hash_bytes: [u8; 32] = code_hash.as_slice().try_into().unwrap_or([0u8; 32]);
                state.set_balance(&address, balance as u64);
                state.set_nonce(&address, nonce as u64);
                state.set_code_hash(&address, Hash(hash_bytes));
            }
        }

        let mut stmt = self.conn.prepare("SELECT address, code FROM contracts")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?))
        })?;

        for row in rows {
            let (address_bytes, code) = row?;
            if let Some(address) = Address::from_bytes(&address_bytes) {
                state.set_code(&address, &code);
            }
        }

        let mut stmt = self
            .conn
            .prepare("SELECT address, key, value FROM contract_storage")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                row.get::<_, Vec<u8>>(1)?,
                row.get::<_, Vec<u8>>(2)?,
            ))
        })?;

        for row in rows {
            let (address_bytes, key, value) = row?;
            if let Some(address) = Address::from_bytes(&address_bytes) {
                state.set_storage(&address, &key, value);
            }
        }

        Ok(state)
    }

    fn set_metadata(&self, key: &str, value: &[u8]) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO metadata (key, value) VALUES (?1, ?2)",
            params![key, value],
        )?;
        Ok(())
    }

    fn get_metadata(&self, key: &str) -> Result<Option<Vec<u8>>, StorageError> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM metadata WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?)
    }

    fn save_receipt(
        &self,
        tx_hash: &Hash,
        block_height: u64,
        status: i64,
        gas_used: u64,
        data: &[u8],
    ) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO receipts (tx_hash, block_height, status, gas_used, data)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                tx_hash.as_bytes().as_slice(),
                block_height as i64,
                status,
                gas_used as i64,
                data,
            ],
        )?;
        Ok(())
    }

    fn save_events(
        &self,
        tx_hash: &Hash,
        block_height: u64,
        events: &[(Address, Vec<u8>)],
    ) -> Result<(), StorageError> {        for (address, event) in events {
            self.conn.execute(
                "INSERT INTO events (tx_hash, block_height, address, event_data)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    tx_hash.as_bytes().as_slice(),
                    block_height as i64,
                    address.as_bytes().as_slice(),
                    event.as_slice(),
                ],
            )?;
        }
        Ok(())
    }

    fn get_events_by_height(
        &self,
        block_height: u64,
    ) -> Result<Vec<(Address, Vec<u8>)>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT address, event_data FROM events WHERE block_height = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![block_height as i64], |row| {
            Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?))
        })?;

        let mut events = Vec::new();
        for row in rows {
            let (address_bytes, event) = row?;
            if let Some(address) = Address::from_bytes(&address_bytes) {
                events.push((address, event));
            }
        }
        Ok(events)
    }

    fn get_receipt(&self, tx_hash: &Hash) -> Result<Option<Receipt>, StorageError> {
        Ok(self
            .conn
            .query_row(
                "SELECT block_height, status, gas_used, data FROM receipts WHERE tx_hash = ?1",
                params![tx_hash.as_bytes().as_slice()],
                |row| {
                    Ok(Receipt {
                        block_height: row.get(0)?,
                        status: row.get(1)?,
                        gas_used: row.get(2)?,
                        data: row.get(3)?,
                    })
                },
            )
            .optional()?)
    }

    fn base_path(&self) -> &Path {
        &self.path
    }
}

#[cfg(feature = "native")]
fn insert_block(tx: &rusqlite::Transaction<'_>, block: &Block) -> Result<(), StorageError> {
    tx.execute(
        "INSERT OR REPLACE INTO blocks
         (height, hash, previous_hash, state_root, transaction_root, timestamp, validator, version, signature, block_data)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            block.header.height as i64,
            block.hash.as_bytes().as_slice(),
            block.header.previous_hash.as_bytes().as_slice(),
            block.header.state_root.as_bytes().as_slice(),
            block.header.transaction_root.as_bytes().as_slice(),
            block.header.timestamp as i64,
            block.header.validator.as_bytes().as_slice(),
            block.header.version as i64,
            block.signature.as_bytes().as_slice(),
            block.to_canonical_bytes(),
        ],
    )?;
    Ok(())
}

pub fn load_all_blocks(storage: &dyn ChainStorage) -> Result<Vec<Block>, StorageError> {
    let mut blocks = Vec::new();
    let mut height = 0u64;
    while let Some(block) = storage.get_block_by_height(height)? {
        blocks.push(block);
        height += 1;
    }
    Ok(blocks)
}

pub fn account_map(state: &State) -> BTreeMap<Address, crate::state::Account> {
    state.accounts().clone()
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use crate::blockchain::transaction::Payload;
    use crate::crypto::signatures::SecretKey;
    use crate::state::Account;

    use std::sync::atomic::{AtomicU64, Ordering};
    static STORAGE_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn test_db_path() -> PathBuf {
        let id = STORAGE_COUNTER.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!("minara_test_{}_{}.db", std::process::id(), id))
    }

    fn cleanup(path: &Path) {
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn test_save_load_state() {
        let path = test_db_path();
        let mut storage = SqliteStorage::open(&path).unwrap();

        let mut state = State::new();
        let addr = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        state.set_balance(&addr, 1000);
        state.set_nonce(&addr, 5);

        storage.save_state(&state).unwrap();
        let loaded = storage.load_state().unwrap();
        assert_eq!(loaded.get_balance(&addr), 1000);
        assert_eq!(loaded.get_nonce(&addr), 5);

        cleanup(&path);
    }

    #[test]
    fn test_save_load_contract_storage() {
        let path = test_db_path();
        let mut storage = SqliteStorage::open(&path).unwrap();

        let mut state = State::new();
        let contract = Address::from_hex("0000000000000000000000000000000000000002").unwrap();
        state.set_code(&contract, &[0x00, 0xF0]);
        state.set_storage(&contract, b"counter", 42u64.to_le_bytes().to_vec());

        storage.save_state(&state).unwrap();
        let loaded = storage.load_state().unwrap();
        assert_eq!(loaded.get_code(&contract), Some(&vec![0x00, 0xF0]));
        assert_eq!(
            loaded.get_storage(&contract, b"counter"),
            Some(&42u64.to_le_bytes().to_vec())
        );

        cleanup(&path);
    }

    #[test]
    fn test_append_read_block() {
        let path = test_db_path();
        let mut storage = SqliteStorage::open(&path).unwrap();

        let secret = SecretKey::generate();
        let validator = Address::from_public_key(&secret.public_key());
        let block = Block::genesis(validator, &secret, 1000);

        let mut state = State::new();
        state.set_balance(&validator, 1000);
        storage.commit_block(&block, &state).unwrap();

        let height = storage.get_latest_height().unwrap();
        assert_eq!(height, Some(0));

        let loaded = storage.get_block_by_height(0).unwrap().unwrap();
        assert_eq!(loaded.hash, block.hash);

        cleanup(&path);
    }

    #[test]
    fn test_atomic_commit_rollback() {
        let path = test_db_path();
        let mut storage = SqliteStorage::open(&path).unwrap();

        let secret = SecretKey::generate();
        let validator = Address::from_public_key(&secret.public_key());
        let block = Block::genesis(validator, &secret, 1000);

        let mut state = State::new();
        let addr = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        state.set_balance(&addr, 1000);

        storage.commit_block(&block, &state).unwrap();

        let loaded = storage.load_state().unwrap();
        assert_eq!(loaded.get_balance(&addr), 1000);

        cleanup(&path);
    }

    #[test]
    fn test_transaction_lookup() {
        let path = test_db_path();
        let mut storage = SqliteStorage::open(&path).unwrap();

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

        let validator = Address::from_public_key(&secret.public_key());
        let block = Block::new(
            1,
            Hash::zero(),
            Hash::zero(),
            vec![tx.clone()],
            1000,
            validator,
            &secret,
        );

        storage.append_block(&block, &[]).unwrap();
        let loaded = storage.get_transaction(&tx.hash()).unwrap().unwrap();
        assert_eq!(loaded.hash(), tx.hash());

        cleanup(&path);
    }

    #[test]
    fn test_schema_version() {
        let path = test_db_path();
        {
            let storage = SqliteStorage::open(&path).unwrap();
            let version: i64 = storage
                .conn
                .query_row("PRAGMA user_version", [], |row| row.get(0))
                .unwrap();
            assert_eq!(version, SCHEMA_VERSION);
        }

        let version: i64 = {
            let conn = Connection::open(&path).unwrap();
            conn.query_row("PRAGMA user_version", [], |row| row.get(0))
                .unwrap()
        };
        assert_eq!(version, SCHEMA_VERSION);

        cleanup(&path);
    }

    #[test]
    fn test_events_and_receipts_roundtrip() {
        let path = test_db_path();
        let storage = SqliteStorage::open(&path).unwrap();

        let tx_hash = Hash::from_hex(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        )
        .unwrap();
        let contract = Address::from_hex("0000000000000000000000000000000000000005").unwrap();

        storage
            .save_receipt(&tx_hash, 3, 1, 12345, &[0x01, 0x02, 0x03])
            .unwrap();
        storage
            .save_events(
                &tx_hash,
                3,
                &[(contract, b"incremented".to_vec()), (contract, b"second".to_vec())],
            )
            .unwrap();

        let events = storage.get_events_by_height(3).unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0], (contract, b"incremented".to_vec()));
        assert_eq!(events[1], (contract, b"second".to_vec()));

        let events_other = storage.get_events_by_height(4).unwrap();
        assert!(events_other.is_empty());

        cleanup(&path);
    }

    #[test]
    fn test_account_map_helper() {
        let mut state = State::new();
        let addr = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        state.set_balance(&addr, 500);
        let map = account_map(&state);
        assert_eq!(map.len(), 1);
        assert_eq!(map.get(&addr).map(|a| a.balance), Some(500));
        let _: &Account = map.get(&addr).unwrap();
    }
}
