pub mod bytecode;
pub mod gas;
pub mod host;
pub mod interpreter;
pub mod memory;

use crate::crypto::Address;
use crate::state::State;
use host::HostContext;
use interpreter::Interpreter;

pub const MAX_CODE_SIZE: usize = 65536;
pub const MAX_CALL_DEPTH: usize = 16;
pub const MAX_STACK_SIZE: usize = 1024;
pub const MAX_MEMORY_SIZE: usize = 65536;
pub const MAX_REGISTERS: usize = 32;

pub const ENTRY_ARGS_BASE: usize = 1024;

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

impl std::error::Error for VmError {}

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

#[derive(Debug, Clone)]
pub struct VmContext {
    pub contract_address: Address,
    pub caller: Address,
    pub value: u64,
    pub gas_limit: u64,
    pub call_depth: usize,
}

#[derive(Debug, Clone)]
pub struct VmResult {
    pub data: Vec<u8>,
    pub events: Vec<Vec<u8>>,
    pub gas_used: u64,
}

pub fn execute_contract(
    contract: &Address,
    caller: &Address,
    method: &str,
    args: &[Vec<u8>],
    state: &mut State,
    gas_limit: u64,
) -> Result<VmResult, Box<dyn std::error::Error>> {
    let code = state.get_code(contract).cloned();
    let Some(code) = code else {
        if state.get_code_hash(contract) == crate::crypto::hashing::Hash::zero() {
            return Err("Contract not found".into());
        }
        return Err("Contract code unavailable".into());
    };

    let context = VmContext {
        contract_address: *contract,
        caller: *caller,
        value: 0,
        gas_limit,
        call_depth: 0,
    };

    let mut interp = Interpreter::new(context);
    let mut host = HostContext::new(state);
    interp.set_entry_point(method, args);

    match interp.execute(&code, &mut host) {
        Ok(_data) => {
            if interp.is_reverted() {
                return Err("Execution reverted".into());
            }
            Ok(VmResult {
                data: interp.decode_return(),
                events: host.events,
                gas_used: gas_limit.saturating_sub(interp.gas_remaining()),
            })
        }
        Err(e) => Err(Box::new(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vm_constants() {
        assert_eq!(MAX_REGISTERS, 32);
        assert_eq!(MAX_CALL_DEPTH, 16);
        assert_eq!(MAX_STACK_SIZE, 1024);
        assert_eq!(MAX_MEMORY_SIZE, 65536);
    }
}
