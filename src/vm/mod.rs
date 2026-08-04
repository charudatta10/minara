pub mod bytecode;
pub mod gas;
pub mod host;
pub mod interpreter;
pub mod memory;

use crate::crypto::Address;
use crate::state::State;
use interpreter::Interpreter;
use host::HostContext;

pub const MAX_CODE_SIZE: usize = 65536;
pub const MAX_CALL_DEPTH: usize = 32;
pub const MAX_STACK_SIZE: usize = 1024;
pub const MAX_MEMORY_SIZE: usize = 1_048_576;
pub const MAX_REGISTERS: usize = 16;

#[derive(Debug)]
pub enum VmError {
    OutOfGas,
    StackOverflow,
    StackUnderflow,
    InvalidOpcode(u8),
    InvalidRegister(u8),
    MemoryAccessOutOfBounds,
    InvalidJump,
    CallDepthExceeded,
    Revert(String),
    Halt,
}

impl std::fmt::Display for VmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VmError::OutOfGas => write!(f, "Out of gas"),
            VmError::StackOverflow => write!(f, "Stack overflow"),
            VmError::StackUnderflow => write!(f, "Stack underflow"),
            VmError::InvalidOpcode(op) => write!(f, "Invalid opcode: {:#04x}", op),
            VmError::InvalidRegister(r) => write!(f, "Invalid register: {}", r),
            VmError::MemoryAccessOutOfBounds => write!(f, "Memory access out of bounds"),
            VmError::InvalidJump => write!(f, "Invalid jump target"),
            VmError::CallDepthExceeded => write!(f, "Call depth exceeded"),
            VmError::Revert(msg) => write!(f, "Revert: {}", msg),
            VmError::Halt => write!(f, "Halt"),
        }
    }
}

pub struct VmContext {
    pub contract_address: Address,
    pub caller: Address,
    pub value: u64,
    pub gas_limit: u64,
    pub call_depth: usize,
}

pub fn execute_contract(
    contract: &Address,
    caller: &Address,
    _method: &str,
    _args: &[Vec<u8>],
    state: &mut State,
    gas_limit: u64,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let code = state.get_code_hash(contract);
    if code == crate::crypto::hashing::Hash::zero() {
        return Err("Contract not found".into());
    }

    let context = VmContext {
        contract_address: *contract,
        caller: *caller,
        value: 0,
        gas_limit,
        call_depth: 0,
    };

    let _interp = Interpreter::new(context);
    let _host = HostContext::new(state);

    Ok(vec![])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vm_constants() {
        assert_eq!(MAX_REGISTERS, 16);
        assert_eq!(MAX_CALL_DEPTH, 32);
        assert_eq!(MAX_STACK_SIZE, 1024);
    }
}
