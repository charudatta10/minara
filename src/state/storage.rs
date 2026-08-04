use crate::blockchain::block::Block;
use crate::crypto::hashing::Hash;
use crate::state::Account;
use crate::crypto::Address;
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 4] = b"MCRS";
const VERSION: u32 = 1;
const MAX_FILE_SIZE: u64 = 1024 * 1024 * 1024;

#[derive(Debug)]
pub enum StorageError {
    Io(io::Error),
    Corrupted(String),
    NotFound,
}

impl std::error::Error for StorageError {}

impl From<io::Error> for StorageError {
    fn from(e: io::Error) -> Self {
        StorageError::Io(e)
    }
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StorageError::Io(e) => write!(f, "IO error: {}", e),
            StorageError::Corrupted(msg) => write!(f, "Corrupted: {}", msg),
            StorageError::NotFound => write!(f, "Not found"),
        }
    }
}

pub struct PersistentStorage {
    base_path: PathBuf,
    blocks_file: PathBuf,
    state_file: PathBuf,
    index_file: PathBuf,
}

impl PersistentStorage {
    pub fn open(base_path: &Path) -> Result<Self, StorageError> {
        fs::create_dir_all(base_path)?;

        let blocks_file = base_path.join("blocks.dat");
        let state_file = base_path.join("state.dat");
        let index_file = base_path.join("index.dat");

        if !blocks_file.exists() {
            let mut f = File::create(&blocks_file)?;
            f.write_all(MAGIC)?;
            f.write_all(&VERSION.to_le_bytes())?;
        }

        if !state_file.exists() {
            let mut f = File::create(&state_file)?;
            f.write_all(MAGIC)?;
            f.write_all(&VERSION.to_le_bytes())?;
        }

        if !index_file.exists() {
            let mut f = File::create(&index_file)?;
            f.write_all(MAGIC)?;
            f.write_all(&VERSION.to_le_bytes())?;
        }

        Ok(PersistentStorage {
            base_path: base_path.to_path_buf(),
            blocks_file,
            state_file,
            index_file,
        })
    }

    pub fn append_block(&self, block: &Block, _tx_hashes: &[Hash]) -> Result<u64, StorageError> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.blocks_file)?;

        let block_bytes = block.to_canonical_bytes();
        let checksum = blake3::hash(&block_bytes);
        let len = block_bytes.len() as u32;

        file.write_all(&len.to_le_bytes())?;
        file.write_all(checksum.as_bytes())?;
        file.write_all(&block_bytes)?;

        let offset = file.seek(SeekFrom::Current(0))? - len as u64 - 4 - 32;

        let mut index_file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.index_file)?;

        index_file.write_all(&block.header.height.to_le_bytes())?;
        index_file.write_all(&offset.to_le_bytes())?;
        index_file.write_all(block.hash.as_bytes())?;

        Ok(offset)
    }

    pub fn read_block(&self, offset: u64) -> Result<Block, StorageError> {
        let mut file = File::open(&self.blocks_file)?;
        file.seek(SeekFrom::Start(offset))?;

        let mut len_bytes = [0u8; 4];
        file.read_exact(&mut len_bytes)?;
        let len = u32::from_le_bytes(len_bytes) as usize;

        if len > crate::blockchain::block::MAX_BLOCK_SIZE {
            return Err(StorageError::Corrupted("Block too large".into()));
        }

        let mut checksum_bytes = [0u8; 32];
        file.read_exact(&mut checksum_bytes)?;

        let mut block_bytes = vec![0u8; len];
        file.read_exact(&mut block_bytes)?;

        let computed = blake3::hash(&block_bytes);
        if computed.as_bytes() != &checksum_bytes {
            return Err(StorageError::Corrupted("Checksum mismatch".into()));
        }

        Block::from_canonical_bytes(&block_bytes)
            .ok_or_else(|| StorageError::Corrupted("Invalid block format".into()))
    }

    pub fn get_block_offset_by_height(&self, height: u64) -> Result<Option<u64>, StorageError> {
        let mut file = File::open(&self.index_file)?;
        let mut buf = [0u8; 4];
        file.read_exact(&mut buf)?;
        let magic = &buf;
        if magic != MAGIC {
            return Err(StorageError::Corrupted("Invalid index magic".into()));
        }
        file.read_exact(&mut buf)?;
        let version = u32::from_le_bytes(buf);
        if version != VERSION {
            return Err(StorageError::Corrupted("Invalid index version".into()));
        }

        loop {
            let mut height_bytes = [0u8; 8];
            match file.read_exact(&mut height_bytes) {
                Ok(()) => {}
                Err(ref e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e.into()),
            }
            let mut offset_bytes = [0u8; 8];
            file.read_exact(&mut offset_bytes)?;
            let mut hash_bytes = [0u8; 32];
            file.read_exact(&mut hash_bytes)?;

            let h = u64::from_le_bytes(height_bytes);
            let off = u64::from_le_bytes(offset_bytes);
            if h == height {
                return Ok(Some(off));
            }
        }
        Ok(None)
    }

    pub fn get_block_by_height(&self, height: u64) -> Result<Option<Block>, StorageError> {
        match self.get_block_offset_by_height(height)? {
            Some(offset) => Ok(Some(self.read_block(offset)?)),
            None => Ok(None),
        }
    }

    pub fn get_latest_height(&self) -> Result<Option<u64>, StorageError> {
        let mut file = File::open(&self.index_file)?;
        let mut buf = [0u8; 4];
        file.read_exact(&mut buf)?;
        if buf != *MAGIC {
            return Ok(None);
        }
        file.read_exact(&mut buf)?;
        if u32::from_le_bytes(buf) != VERSION {
            return Ok(None);
        }

        let mut last_height = None;
        loop {
            let mut height_bytes = [0u8; 8];
            match file.read_exact(&mut height_bytes) {
                Ok(()) => {}
                Err(ref e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e.into()),
            }
            let mut offset_bytes = [0u8; 8];
            file.read_exact(&mut offset_bytes)?;
            let mut hash_bytes = [0u8; 32];
            file.read_exact(&mut hash_bytes)?;

            last_height = Some(u64::from_le_bytes(height_bytes));
        }
        Ok(last_height)
    }

    pub fn save_state(&self, accounts: &BTreeMap<Address, Account>) -> Result<(), StorageError> {
        let mut file = File::create(&self.state_file)?;
        file.write_all(MAGIC)?;
        file.write_all(&VERSION.to_le_bytes())?;
        file.write_all(&(accounts.len() as u32).to_le_bytes())?;

        for (addr, account) in accounts {
            file.write_all(addr.as_bytes())?;
            file.write_all(&account.nonce.to_le_bytes())?;
            file.write_all(&account.balance.to_le_bytes())?;
            file.write_all(account.code_hash.as_bytes())?;
            file.write_all(account.storage_root.as_bytes())?;
        }
        Ok(())
    }

    pub fn load_state(&self) -> Result<BTreeMap<Address, Account>, StorageError> {
        let mut file = File::open(&self.state_file)?;
        let mut buf = [0u8; 4];
        file.read_exact(&mut buf)?;
        if buf != *MAGIC {
            return Err(StorageError::Corrupted("Invalid state magic".into()));
        }
        file.read_exact(&mut buf)?;
        if u32::from_le_bytes(buf) != VERSION {
            return Err(StorageError::Corrupted("Invalid state version".into()));
        }

        let mut count_bytes = [0u8; 4];
        file.read_exact(&mut count_bytes)?;
        let count = u32::from_le_bytes(count_bytes) as usize;

        let mut accounts = BTreeMap::new();
        for _ in 0..count {
            let mut addr_bytes = [0u8; 20];
            file.read_exact(&mut addr_bytes)?;
            let address = Address::from_bytes(&addr_bytes)
                .ok_or_else(|| StorageError::Corrupted("Invalid address".into()))?;

            let mut nonce_bytes = [0u8; 8];
            file.read_exact(&mut nonce_bytes)?;
            let nonce = u64::from_le_bytes(nonce_bytes);

            let mut balance_bytes = [0u8; 8];
            file.read_exact(&mut balance_bytes)?;
            let balance = u64::from_le_bytes(balance_bytes);

            let mut code_hash_bytes = [0u8; 32];
            file.read_exact(&mut code_hash_bytes)?;
            let code_hash = Hash(code_hash_bytes);

            let mut storage_root_bytes = [0u8; 32];
            file.read_exact(&mut storage_root_bytes)?;
            let storage_root = Hash(storage_root_bytes);

            accounts.insert(
                address,
                Account {
                    address,
                    nonce,
                    balance,
                    code_hash,
                    storage_root,
                },
            );
        }
        Ok(accounts)
    }

    pub fn base_path(&self) -> &Path {
        &self.base_path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blockchain::block::Block;
    use crate::crypto::hashing::Hash;
    use crate::crypto::signatures::SecretKey;

    use std::sync::atomic::{AtomicU64, Ordering};
    static STORAGE_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn test_storage_path() -> PathBuf {
        let id = STORAGE_COUNTER.fetch_add(1, Ordering::SeqCst);
        let mut path = std::env::temp_dir();
        path.push(format!("microchain_test_{}_{:?}", std::process::id(), id));
        path
    }

    #[test]
    fn test_save_load_state() {
        let path = test_storage_path();
        let storage = PersistentStorage::open(&path).unwrap();

        let mut accounts = BTreeMap::new();
        let addr = Address::from_hex("0000000000000000000000000000000000000001").unwrap();
        accounts.insert(
            addr,
            Account {
                address: addr,
                nonce: 5,
                balance: 1000,
                code_hash: Hash::zero(),
                storage_root: Hash::zero(),
            },
        );

        storage.save_state(&accounts).unwrap();
        let loaded = storage.load_state().unwrap();
        assert_eq!(loaded.get(&addr).unwrap().balance, 1000);
        assert_eq!(loaded.get(&addr).unwrap().nonce, 5);

        let _ = fs::remove_dir_all(&path);
    }

    #[test]
    fn test_append_read_block() {
        let path = test_storage_path();
        let storage = PersistentStorage::open(&path).unwrap();

        let secret = SecretKey::generate();
        let validator = Address::from_public_key(&secret.public_key());
        let block = Block::genesis(validator, &secret, 1000);

        storage.append_block(&block, &[]).unwrap();

        let height = storage.get_latest_height().unwrap();
        assert_eq!(height, Some(0));

        let loaded = storage.get_block_by_height(0).unwrap().unwrap();
        assert_eq!(loaded.hash, block.hash);

        let _ = fs::remove_dir_all(&path);
    }
}
