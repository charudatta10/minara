//! Browser (wasm) storage backend backed by sqlite-wasm running in the host
//! page. Every operation is a synchronous call across the JS bridge:
//!
//! ```text
//! Rust: minara_js_sql(req_ptr, req_len, out_ptr, out_cap) -> i32
//!   req  = JSON {op: "exec"|"query", sql, params: [[type, value], ...]}
//!   out  = JSON response written by JS   (exec: {"ok":true},
//!                                         query: {"ok":true, "rows": [...]})
//!   ret >= 0  -> success, ret bytes written
//!   ret == -1 -> JS bridge error
//!   ret < -1  -> -ret bytes of capacity required (caller retries)
//! ```
//!
//! Value encoding for parameters and result cells:
//! `["u", n]` integer, `["s", "text"]`, `["b", "<hex>"]` blob, `null` NULL.

use crate::blockchain::block::Block;
use crate::blockchain::transaction::Transaction;
use crate::crypto::hashing::Hash;
use crate::crypto::Address;
use crate::state::State;
use crate::state::storage::{ChainStorage, Receipt, SCHEMA_SQL, SCHEMA_VERSION, StorageError};
use std::path::{Path, PathBuf};

#[link(wasm_import_module = "minara")]
extern "C" {
    fn minara_js_sql(req: *const u8, req_len: usize, out: *mut u8, out_cap: usize) -> i32;
}

/// Positional SQL parameter encoded for the JS bridge.
enum Param<'a> {
    U(u64),
    I(i64),
    S(&'a str),
    B(&'a [u8]),
}

pub struct WasmStorage {
    path: PathBuf,
}

impl WasmStorage {
    pub fn new() -> Result<Self, StorageError> {
        let storage = WasmStorage {
            path: PathBuf::from("minara.db"),
        };
        // Idempotent: CREATE TABLE IF NOT EXISTS / CREATE INDEX IF NOT EXISTS.
        storage.exec(SCHEMA_SQL, &[])?;
        storage.exec(&format!("PRAGMA user_version = {}", SCHEMA_VERSION), &[])?;
        Ok(storage)
    }

    fn exec(&self, sql: &str, params: &[Param<'_>]) -> Result<(), StorageError> {
        bridge_call("exec", sql, params).map(|_| ())
    }

    fn query(&self, sql: &str, params: &[Param<'_>]) -> Result<Vec<serde_json::Value>, StorageError> {
        let res = bridge_call("query", sql, params)?;
        Ok(res
            .get("rows")
            .and_then(|r| r.as_array())
            .cloned()
            .unwrap_or_default())
    }

    fn rows_to_vec<T>(
        &self,
        rows: Vec<serde_json::Value>,
        f: impl Fn(&serde_json::Value) -> Option<T>,
    ) -> Result<Vec<T>, StorageError> {
        Ok(rows.iter().filter_map(f).collect())
    }
}

impl ChainStorage for WasmStorage {
    fn append_block(
        &mut self,
        block: &Block,
        _transactions: &[Transaction],
    ) -> Result<(), StorageError> {
        self.exec(
            "INSERT OR REPLACE INTO blocks
             (height, hash, previous_hash, state_root, transaction_root, timestamp, validator, version, signature, block_data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            &[
                Param::U(block.header.height),
                Param::B(block.hash.as_bytes()),
                Param::B(block.header.previous_hash.as_bytes()),
                Param::B(block.header.state_root.as_bytes()),
                Param::B(block.header.transaction_root.as_bytes()),
                Param::U(block.header.timestamp),
                Param::B(block.header.validator.as_bytes()),
                Param::U(block.header.version as u64),
                Param::B(block.signature.as_bytes()),
                Param::B(&block.to_canonical_bytes()),
            ],
        )?;
        for (tx_index, t) in block.transactions.iter().enumerate() {
            self.exec(
                "INSERT OR REPLACE INTO transactions (tx_hash, block_height, tx_index, tx_data)
                 VALUES (?1, ?2, ?3, ?4)",
                &[
                    Param::B(t.hash().as_bytes()),
                    Param::U(block.header.height),
                    Param::U(tx_index as u64),
                    Param::B(&t.to_canonical_bytes()),
                ],
            )?;
        }
        Ok(())
    }

    fn commit_block(&mut self, block: &Block, state: &State) -> Result<(), StorageError> {
        self.append_block(block, &[])?;

        self.exec("DELETE FROM accounts", &[])?;
        self.exec("DELETE FROM contracts", &[])?;
        self.exec("DELETE FROM contract_storage", &[])?;

        for (address, account) in state.accounts() {
            self.exec(
                "INSERT INTO accounts (address, nonce, balance, code_hash, storage_root)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                &[
                    Param::B(address.as_bytes()),
                    Param::U(account.nonce),
                    Param::U(account.balance),
                    Param::B(account.code_hash.as_bytes()),
                    Param::B(account.storage_root.as_bytes()),
                ],
            )?;
        }

        for (address, code) in state.contract_code() {
            let deployer = state.get_storage(address, b"_deployer").cloned();
            let deployed_nonce = state
                .get_storage(address, b"_nonce")
                .map(|v| i64::from_le_bytes(v.as_slice().try_into().unwrap_or([0u8; 8])));
            self.exec(
                "INSERT INTO contracts (address, code, deployer, deployed_nonce, deployed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                &[
                    Param::B(address.as_bytes()),
                    Param::B(code),
                    match deployer.as_deref() {
                        Some(d) => Param::B(d),
                        None => Param::B(&[]),
                    },
                    match deployed_nonce {
                        Some(n) => Param::I(n),
                        None => Param::U(0),
                    },
                    Param::U(block.header.timestamp),
                ],
            )?;
        }

        for (address, entries) in state.contract_storage() {
            for (key, value) in entries {
                self.exec(
                    "INSERT INTO contract_storage (address, key, value) VALUES (?1, ?2, ?3)",
                    &[
                        Param::B(address.as_bytes()),
                        Param::B(key),
                        Param::B(value),
                    ],
                )?;
            }
        }

        Ok(())
    }

    fn get_block_by_height(&self, height: u64) -> Result<Option<Block>, StorageError> {
        let rows = self.query(
            "SELECT block_data FROM blocks WHERE height = ?1",
            &[Param::U(height)],
        )?;
        let bytes = rows.first().and_then(|r| cell_bytes(r.get(0)));
        match bytes {
            Some(bytes) => Block::from_canonical_bytes(&bytes)
                .map(Some)
                .ok_or_else(|| StorageError::Corrupted("Invalid block data".into())),
            None => Ok(None),
        }
    }

    fn get_latest_height(&self) -> Result<Option<u64>, StorageError> {
        let rows = self.query("SELECT MAX(height) FROM blocks", &[])?;
        let max = cell_u64(rows.first().and_then(|r| r.get(0)));
        Ok(max)
    }

    fn get_transaction(&self, hash: &Hash) -> Result<Option<Transaction>, StorageError> {
        let rows = self.query(
            "SELECT tx_data FROM transactions WHERE tx_hash = ?1",
            &[Param::B(hash.as_bytes())],
        )?;
        let bytes = rows.first().and_then(|r| cell_bytes(r.get(0)));
        match bytes {
            Some(bytes) => Transaction::from_canonical_bytes(&bytes)
                .map(Some)
                .ok_or_else(|| StorageError::Corrupted("Invalid transaction data".into())),
            None => Ok(None),
        }
    }

    fn get_transactions_by_height(&self, height: u64) -> Result<Vec<Transaction>, StorageError> {
        let rows = self.query(
            "SELECT tx_data FROM transactions WHERE block_height = ?1 ORDER BY tx_index",
            &[Param::U(height)],
        )?;
        self.rows_to_vec(rows, |row| {
            cell_bytes(row.get(0)).and_then(|b| Transaction::from_canonical_bytes(&b))
        })
    }

    fn save_state(&mut self, state: &State) -> Result<(), StorageError> {
        self.exec("DELETE FROM accounts", &[])?;
        self.exec("DELETE FROM contracts", &[])?;
        self.exec("DELETE FROM contract_storage", &[])?;

        for (address, account) in state.accounts() {
            self.exec(
                "INSERT INTO accounts (address, nonce, balance, code_hash, storage_root)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                &[
                    Param::B(address.as_bytes()),
                    Param::U(account.nonce),
                    Param::U(account.balance),
                    Param::B(account.code_hash.as_bytes()),
                    Param::B(account.storage_root.as_bytes()),
                ],
            )?;
        }

        for (address, code) in state.contract_code() {
            self.exec(
                "INSERT INTO contracts (address, code, deployer, deployed_nonce, deployed_at)
                 VALUES (?1, ?2, NULL, NULL, NULL)",
                &[Param::B(address.as_bytes()), Param::B(code)],
            )?;
        }

        for (address, entries) in state.contract_storage() {
            for (key, value) in entries {
                self.exec(
                    "INSERT INTO contract_storage (address, key, value) VALUES (?1, ?2, ?3)",
                    &[
                        Param::B(address.as_bytes()),
                        Param::B(key),
                        Param::B(value),
                    ],
                )?;
            }
        }

        Ok(())
    }

    fn load_state(&self) -> Result<State, StorageError> {
        let mut state = State::new();

        let rows = self.query(
            "SELECT address, nonce, balance, code_hash, storage_root FROM accounts",
            &[],
        )?;
        for row in &rows {
            let address_bytes = cell_bytes(row.get(0));
            let nonce = cell_u64(row.get(1)).unwrap_or(0);
            let balance = cell_u64(row.get(2)).unwrap_or(0);
            let code_hash = cell_bytes(row.get(3)).unwrap_or_default();
            if let Some(address) = address_bytes.and_then(|b| Address::from_bytes(&b)) {
                let mut hash_bytes = [0u8; 32];
                hash_bytes.copy_from_slice(&code_hash[..code_hash.len().min(32)]);
                state.set_balance(&address, balance);
                state.set_nonce(&address, nonce);
                state.set_code_hash(&address, Hash(hash_bytes));
            }
        }

        let rows = self.query("SELECT address, code FROM contracts", &[])?;
        for row in &rows {
            let address = cell_bytes(row.get(0));
            let code = cell_bytes(row.get(1));
            if let (Some(address), Some(code)) = (address, code) {
                if let Some(address) = Address::from_bytes(&address) {
                    state.set_code(&address, &code);
                }
            }
        }

        let rows = self.query("SELECT address, key, value FROM contract_storage", &[])?;
        for row in &rows {
            let address = cell_bytes(row.get(0));
            let key = cell_bytes(row.get(1));
            let value = cell_bytes(row.get(2));
            if let (Some(address), Some(key), Some(value)) = (address, key, value) {
                if let Some(address) = Address::from_bytes(&address) {
                    state.set_storage(&address, &key, value);
                }
            }
        }

        Ok(state)
    }

    fn set_metadata(&self, key: &str, value: &[u8]) -> Result<(), StorageError> {
        self.exec(
            "INSERT OR REPLACE INTO metadata (key, value) VALUES (?1, ?2)",
            &[Param::S(key), Param::B(value)],
        )
    }

    fn get_metadata(&self, key: &str) -> Result<Option<Vec<u8>>, StorageError> {
        let rows = self.query(
            "SELECT value FROM metadata WHERE key = ?1",
            &[Param::S(key)],
        )?;
        Ok(rows.first().and_then(|r| cell_bytes(r.get(0))))
    }

    fn save_receipt(
        &self,
        tx_hash: &Hash,
        block_height: u64,
        status: i64,
        gas_used: u64,
        data: &[u8],
    ) -> Result<(), StorageError> {
        self.exec(
            "INSERT OR REPLACE INTO receipts (tx_hash, block_height, status, gas_used, data)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            &[
                Param::B(tx_hash.as_bytes()),
                Param::U(block_height),
                Param::I(status),
                Param::U(gas_used),
                Param::B(data),
            ],
        )
    }

    fn save_events(
        &self,
        tx_hash: &Hash,
        block_height: u64,
        events: &[(Address, Vec<u8>)],
    ) -> Result<(), StorageError> {
        for (address, event) in events {
            self.exec(
                "INSERT INTO events (tx_hash, block_height, address, event_data)
                 VALUES (?1, ?2, ?3, ?4)",
                &[
                    Param::B(tx_hash.as_bytes()),
                    Param::U(block_height),
                    Param::B(address.as_bytes()),
                    Param::B(event),
                ],
            )?;
        }
        Ok(())
    }

    fn get_events_by_height(
        &self,
        block_height: u64,
    ) -> Result<Vec<(Address, Vec<u8>)>, StorageError> {
        let rows = self.query(
            "SELECT address, event_data FROM events WHERE block_height = ?1 ORDER BY id",
            &[Param::U(block_height)],
        )?;
        let mut events = Vec::new();
        for row in &rows {
            if let (Some(address), Some(event)) =
                (cell_bytes(row.get(0)), cell_bytes(row.get(1)))
            {
                if let Some(address) = Address::from_bytes(&address) {
                    events.push((address, event));
                }
            }
        }
        Ok(events)
    }

    fn get_receipt(&self, tx_hash: &Hash) -> Result<Option<Receipt>, StorageError> {
        let rows = self.query(
            "SELECT block_height, status, gas_used, data FROM receipts WHERE tx_hash = ?1",
            &[Param::B(tx_hash.as_bytes())],
        )?;
        match rows.first() {
            Some(row) => Ok(Some(Receipt {
                block_height: cell_u64(row.get(0)).unwrap_or(0) as i64,
                status: cell_u64(row.get(1)).unwrap_or(0) as i64,
                gas_used: cell_u64(row.get(2)).unwrap_or(0) as i64,
                data: cell_bytes(row.get(3)),
            })),
            None => Ok(None),
        }
    }

    fn base_path(&self) -> &Path {
        &self.path
    }
}

fn bridge_call(
    op: &str,
    sql: &str,
    params: &[Param<'_>],
) -> Result<serde_json::Value, StorageError> {
    let params_json: Vec<serde_json::Value> = params
        .iter()
        .map(|p| match p {
            Param::U(v) => serde_json::json!(["u", v]),
            Param::I(v) => serde_json::json!(["i", v]),
            Param::S(s) => serde_json::json!(["s", s]),
            Param::B(b) => serde_json::json!(["b", hex_encode(b)]),
        })
        .collect();
    let req = serde_json::json!({ "op": op, "sql": sql, "params": params_json });
    let req_bytes = req.to_string().into_bytes();

    let mut cap = 64 * 1024usize;
    loop {
        let mut buf = vec![0u8; cap];
        let ret = unsafe {
            minara_js_sql(req_bytes.as_ptr(), req_bytes.len(), buf.as_mut_ptr(), buf.capacity())
        };
        if ret >= 0 {
            buf.truncate(ret as usize);
            if buf.is_empty() {
                return Ok(serde_json::json!({ "ok": true }));
            }
            return serde_json::from_slice(&buf)
                .map_err(|_| StorageError::Corrupted("Invalid bridge response".into()));
        }
        if ret == -1 {
            return Err(StorageError::Corrupted("JS SQL bridge error".into()));
        }
        let needed = (-ret) as usize;
        cap = if needed > cap { needed } else { cap * 2 };
    }
}

fn cell_u64(cell: Option<&serde_json::Value>) -> Option<u64> {
    match cell {
        None => None,
        Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Array(a)) if a.len() >= 2 => match a[0].as_str() {
            Some("u") => a[1].as_u64(),
            Some("i") => a[1].as_i64().map(|v| v.max(0) as u64),
            _ => None,
        },
        _ => None,
    }
}

fn cell_bytes(cell: Option<&serde_json::Value>) -> Option<Vec<u8>> {
    match cell {
        None => None,
        Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Array(a)) if a.len() >= 2 => match a[0].as_str() {
            Some("b") => a[1].as_str().and_then(hex_decode),
            Some("s") => a[1].as_str().map(|s| s.as_bytes().to_vec()),
            _ => None,
        },
        _ => None,
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

fn hex_decode(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    for i in (0..hex.len()).step_by(2) {
        out.push(u8::from_str_radix(&hex[i..i + 2], 16).ok()?);
    }
    Some(out)
}
