use crate::vm::{VmError, MAX_MEMORY_SIZE};

#[derive(Debug)]
pub struct Memory {
    data: Vec<u8>,
    size: usize,
}

impl Memory {
    pub fn new() -> Self {
        Memory {
            data: vec![0u8; MAX_MEMORY_SIZE],
            size: 0,
        }
    }

    pub fn with_capacity(_capacity: usize) -> Self {
        Memory::new()
    }

    pub fn store(&mut self, offset: usize, value: &[u8]) -> Result<(), VmError> {
        let end = offset
            .checked_add(value.len())
            .ok_or(VmError::MemoryAccessOutOfBounds)?;
        if end > MAX_MEMORY_SIZE {
            return Err(VmError::MemoryAccessOutOfBounds);
        }
        self.data[offset..end].copy_from_slice(value);
        if end > self.size {
            self.size = end;
        }
        Ok(())
    }

    pub fn load(&self, offset: usize, len: usize) -> Result<&[u8], VmError> {
        let end = offset
            .checked_add(len)
            .ok_or(VmError::MemoryAccessOutOfBounds)?;
        if end > MAX_MEMORY_SIZE {
            return Err(VmError::MemoryAccessOutOfBounds);
        }
        Ok(&self.data[offset..end])
    }

    pub fn load_u64(&self, offset: usize) -> Result<u64, VmError> {
        let bytes = self.load(offset, 8)?;
        Ok(u64::from_le_bytes(bytes.try_into().unwrap()))
    }

    pub fn store_u64(&mut self, offset: usize, value: u64) -> Result<(), VmError> {
        self.store(offset, &value.to_le_bytes())
    }

    pub fn size(&self) -> usize {
        self.size
    }

    pub fn data(&self) -> &[u8] {
        &self.data[..self.size]
    }

    pub fn clear(&mut self) {
        self.size = 0;
    }
}

impl Default for Memory {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_memory_store_load() {
        let mut mem = Memory::new();
        mem.store(0, &[1, 2, 3, 4]).unwrap();
        assert_eq!(mem.load(0, 4).unwrap(), &[1, 2, 3, 4]);
    }

    #[test]
    fn test_memory_u64() {
        let mut mem = Memory::new();
        mem.store_u64(0, 123456789).unwrap();
        assert_eq!(mem.load_u64(0).unwrap(), 123456789);
    }

    #[test]
    fn test_memory_out_of_bounds() {
        let mem = Memory::new();
        assert_eq!(mem.load(0, 10).unwrap(), &[0u8; 10]);
        assert!(mem.load(MAX_MEMORY_SIZE - 4, 8).is_err());
        let mut mem = Memory::new();
        assert!(mem.store(MAX_MEMORY_SIZE - 4, &[1, 2, 3]).is_ok());
        assert!(mem.store(MAX_MEMORY_SIZE - 4, &[1, 2, 3, 4, 5]).is_err());
    }

    #[test]
    fn test_memory_resize() {
        let mut mem = Memory::new();
        mem.store(100, &[1, 2, 3]).unwrap();
        assert_eq!(mem.size(), 103);
    }

    #[test]
    fn test_memory_clear() {
        let mut mem = Memory::new();
        mem.store(0, &[1, 2, 3]).unwrap();
        mem.clear();
        assert_eq!(mem.size(), 0);
    }
}
