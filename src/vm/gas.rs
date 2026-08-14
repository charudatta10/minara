use crate::vm::bytecode::Opcode;

pub const GAS_BASE: u64 = 1;
pub const GAS_STORAGE_READ: u64 = 200;
pub const GAS_STORAGE_WRITE: u64 = 5000;
pub const GAS_HASH: u64 = 30;
pub const GAS_VERIFY: u64 = 1500;
pub const GAS_ZK_COMMIT: u64 = 5000;
pub const GAS_ZK_VERIFY: u64 = 50000;
pub const GAS_CALL: u64 = 4000;
pub const GAS_CREATE: u64 = 32000;
pub const GAS_TRANSFER: u64 = 9000;
pub const GAS_MEMORY: u64 = 3;
pub const GAS_LOG: u64 = 375;
pub const GAS_MEMCOPY: u64 = 24;

pub fn gas_cost(opcode: Opcode) -> u64 {
    match opcode {
        Opcode::NOP => 0,
        Opcode::MOV => 1,
        Opcode::LOAD | Opcode::STORE => GAS_MEMORY,
        Opcode::ADD | Opcode::SUB | Opcode::MUL | Opcode::DIV | Opcode::MOD => 3,
        Opcode::AND | Opcode::OR | Opcode::XOR | Opcode::NOT | Opcode::SHL | Opcode::SHR => 3,
        Opcode::EQ | Opcode::NE | Opcode::LT | Opcode::LE | Opcode::GT | Opcode::GE => 3,
        Opcode::JMP => 8,
        Opcode::JZ | Opcode::JNZ => 10,
        Opcode::CALL | Opcode::CONTRACTCALL => GAS_CALL,
        Opcode::RET => 2,
        Opcode::PUSH | Opcode::POP => 2,
        Opcode::SLOAD => GAS_STORAGE_READ,
        Opcode::SSTORE | Opcode::SDELETE => GAS_STORAGE_WRITE,
        Opcode::CALLER | Opcode::ADDRESS | Opcode::BALANCE => 2,
        Opcode::TRANSFER => GAS_TRANSFER,
        Opcode::HASH => GAS_HASH,
        Opcode::VERIFY => GAS_VERIFY,
        Opcode::PEDERSEN_COMMIT => GAS_ZK_COMMIT,
        Opcode::ZK_RANGEPROOF => GAS_ZK_VERIFY,
        Opcode::EMIT => GAS_LOG,
        Opcode::MEMCOPY => GAS_MEMCOPY,
        Opcode::HALT | Opcode::REVERT => 0,
    }
}

pub fn memory_gas_cost(bytes: usize) -> u64 {
    let words = bytes.div_ceil(32);
    (words as u64)
        .saturating_mul(3)
        .saturating_add((words as u64).saturating_mul(words as u64) / 512)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gas_costs() {
        assert_eq!(gas_cost(Opcode::NOP), 0);
        assert_eq!(gas_cost(Opcode::ADD), 3);
        assert_eq!(gas_cost(Opcode::SLOAD), 200);
        assert_eq!(gas_cost(Opcode::SSTORE), 5000);
        assert_eq!(gas_cost(Opcode::HASH), 30);
        assert_eq!(gas_cost(Opcode::PEDERSEN_COMMIT), 5000);
        assert_eq!(gas_cost(Opcode::ZK_RANGEPROOF), 50000);
        assert_eq!(gas_cost(Opcode::CALL), 4000);
        assert_eq!(gas_cost(Opcode::TRANSFER), 9000);
        assert_eq!(gas_cost(Opcode::MEMCOPY), 24);
    }

    #[test]
    fn test_memory_gas() {
        assert_eq!(memory_gas_cost(0), 0);
        assert_eq!(memory_gas_cost(1), 3);
        assert_eq!(memory_gas_cost(32), 3);
    }
}
