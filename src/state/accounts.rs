use crate::crypto::hashing::Hash;
use crate::crypto::Address;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Account {
    pub address: Address,
    pub nonce: u64,
    pub balance: u64,
    pub code_hash: Hash,
    pub storage_root: Hash,
}

impl Account {
    pub fn new(address: Address) -> Self {
        Account {
            address,
            nonce: 0,
            balance: 0,
            code_hash: Hash::zero(),
            storage_root: Hash::zero(),
        }
    }

    pub fn is_contract(&self) -> bool {
        self.code_hash != Hash::zero()
    }

    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(self.address.as_bytes());
        data.extend_from_slice(&self.nonce.to_le_bytes());
        data.extend_from_slice(&self.balance.to_le_bytes());
        data.extend_from_slice(self.code_hash.as_bytes());
        data.extend_from_slice(self.storage_root.as_bytes());
        data
    }
}

#[derive(Debug, Clone, Default)]
pub struct State {
    accounts: BTreeMap<Address, Account>,
    contract_storage: BTreeMap<Address, BTreeMap<Vec<u8>, Vec<u8>>>,
    contract_code: BTreeMap<Address, Vec<u8>>,
    snapshot: Option<StateSnapshot>,
}

#[derive(Debug, Clone, Default)]
struct StateSnapshot {
    accounts: BTreeMap<Address, Account>,
    contract_storage: BTreeMap<Address, BTreeMap<Vec<u8>, Vec<u8>>>,
    contract_code: BTreeMap<Address, Vec<u8>>,
}

impl State {
    pub fn new() -> Self {
        State::default()
    }

    pub fn get_account(&self, address: &Address) -> Option<&Account> {
        self.accounts.get(address)
    }

    pub fn get_account_mut(&mut self, address: &Address) -> &mut Account {
        self.accounts
            .entry(*address)
            .or_insert_with(|| Account::new(*address))
    }

    pub fn set_balance(&mut self, address: &Address, balance: u64) {
        let account = self.get_account_mut(address);
        account.balance = balance;
    }

    pub fn get_balance(&self, address: &Address) -> u64 {
        self.accounts.get(address).map(|a| a.balance).unwrap_or(0)
    }

    pub fn set_nonce(&mut self, address: &Address, nonce: u64) {
        let account = self.get_account_mut(address);
        account.nonce = nonce;
    }

    pub fn get_nonce(&self, address: &Address) -> u64 {
        self.accounts.get(address).map(|a| a.nonce).unwrap_or(0)
    }

    pub fn set_code(&mut self, address: &Address, code: &[u8]) {
        self.contract_code.insert(*address, code.to_vec());
        let code_hash = Hash::from_data(code);
        let account = self.get_account_mut(address);
        account.code_hash = code_hash;
    }

    pub fn set_code_hash(&mut self, address: &Address, code_hash: Hash) {
        let account = self.get_account_mut(address);
        account.code_hash = code_hash;
    }

    pub fn get_code(&self, address: &Address) -> Option<&Vec<u8>> {
        self.contract_code.get(address)
    }

    pub fn get_code_hash(&self, address: &Address) -> Hash {
        self.accounts
            .get(address)
            .map(|a| a.code_hash)
            .unwrap_or(Hash::zero())
    }

    pub fn set_storage(&mut self, address: &Address, key: &[u8], value: Vec<u8>) {
        self.contract_storage
            .entry(*address)
            .or_default()
            .insert(key.to_vec(), value);
    }

    pub fn get_storage(&self, address: &Address, key: &[u8]) -> Option<&Vec<u8>> {
        self.contract_storage.get(address)?.get(key)
    }

    pub fn delete_storage(&mut self, address: &Address, key: &[u8]) {
        if let Some(map) = self.contract_storage.get_mut(address) {
            map.remove(key);
        }
    }

    pub fn compute_state_root(&self) -> Hash {
        let mut hasher = blake3::Hasher::new();
        for (addr, account) in &self.accounts {
            hasher.update(addr.as_bytes());
            hasher.update(&account.to_canonical_bytes());
        }
        let result = hasher.finalize();
        let mut hash = [0u8; 32];
        hash.copy_from_slice(result.as_bytes());
        Hash(hash)
    }

    pub fn snapshot(&mut self) {
        self.snapshot = Some(StateSnapshot {
            accounts: self.accounts.clone(),
            contract_storage: self.contract_storage.clone(),
            contract_code: self.contract_code.clone(),
        });
    }

    pub fn rollback(&mut self) {
        if let Some(snap) = self.snapshot.take() {
            self.accounts = snap.accounts;
            self.contract_storage = snap.contract_storage;
            self.contract_code = snap.contract_code;
        }
    }

    pub fn clear_snapshot(&mut self) {
        self.snapshot = None;
    }

    pub fn accounts(&self) -> &BTreeMap<Address, Account> {
        &self.accounts
    }

    pub fn contract_storage(&self) -> &BTreeMap<Address, BTreeMap<Vec<u8>, Vec<u8>>> {
        &self.contract_storage
    }

    pub fn contract_code(&self) -> &BTreeMap<Address, Vec<u8>> {
        &self.contract_code
    }

    pub fn storage_entries(&self, address: &Address) -> Vec<(Vec<u8>, Vec<u8>)> {
        self.contract_storage
            .get(address)
            .map(|map| map.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_account_creation() {
        let addr = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        let account = Account::new(addr);
        assert_eq!(account.nonce, 0);
        assert_eq!(account.balance, 0);
        assert!(!account.is_contract());
    }

    #[test]
    fn test_state_balance() {
        let mut state = State::new();
        let addr = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        state.set_balance(&addr, 1000);
        assert_eq!(state.get_balance(&addr), 1000);
    }

    #[test]
    fn test_state_nonce() {
        let mut state = State::new();
        let addr = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        state.set_nonce(&addr, 5);
        assert_eq!(state.get_nonce(&addr), 5);
    }

    #[test]
    fn test_state_storage() {
        let mut state = State::new();
        let addr = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        state.set_storage(&addr, b"key1", b"value1".to_vec());
        assert_eq!(state.get_storage(&addr, b"key1"), Some(&b"value1".to_vec()));
    }

    #[test]
    fn test_state_snapshot_rollback() {
        let mut state = State::new();
        let addr = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        state.set_balance(&addr, 1000);
        state.snapshot();
        state.set_balance(&addr, 500);
        assert_eq!(state.get_balance(&addr), 500);
        state.rollback();
        assert_eq!(state.get_balance(&addr), 1000);
    }

    #[test]
    fn test_state_root_deterministic() {
        let mut state = State::new();
        let addr = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        state.set_balance(&addr, 1000);
        let root1 = state.compute_state_root();
        let root2 = state.compute_state_root();
        assert_eq!(root1, root2);
    }

    #[test]
    fn test_state_root_changes() {
        let mut state = State::new();
        let root1 = state.compute_state_root();
        let addr = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        state.set_balance(&addr, 1000);
        let root2 = state.compute_state_root();
        assert_ne!(root1, root2);
    }
}
