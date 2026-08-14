use crate::vm::bytecode::{BytecodeParser, Instruction, Opcode, Operand};
use crate::vm::gas::gas_cost;
use crate::vm::host::HostContext;
use crate::vm::memory::Memory;
use crate::vm::{
    VmContext, VmError, ENTRY_ARGS_BASE, MAX_CALL_DEPTH, MAX_MEMORY_SIZE, MAX_REGISTERS,
    MAX_STACK_SIZE,
};

pub struct Interpreter {
    registers: [u64; MAX_REGISTERS],
    stack: Vec<u64>,
    memory: Memory,
    pc: usize,
    gas_remaining: u64,
    context: VmContext,
    call_stack: Vec<CallFrame>,
    reverted: bool,
    method_selector: u64,
    args: Vec<Vec<u8>>,
    entry_args_end: usize,
    context_top: usize,
}

pub const REG_METHOD_SELECTOR: usize = 13;
pub const REG_ARG_COUNT: usize = 14;
pub const REG_RETURN_VALUE: usize = 15;

const ADDRESS_STR_SIZE: usize = 8 + 20;

#[derive(Clone)]
struct CallFrame {
    return_pc: usize,
    memory_size: usize,
    stack_depth: usize,
    register_save: [u64; MAX_REGISTERS],
    return_reg: usize,
}

impl Interpreter {
    pub fn new(context: VmContext) -> Self {
        Interpreter {
            registers: [0u64; MAX_REGISTERS],
            stack: Vec::with_capacity(MAX_STACK_SIZE),
            memory: Memory::new(),
            pc: 0,
            gas_remaining: context.gas_limit,
            context,
            call_stack: Vec::new(),
            reverted: false,
            method_selector: 0,
            args: Vec::new(),
            entry_args_end: 0,
            context_top: MAX_MEMORY_SIZE,
        }
    }

    pub fn set_entry_point(&mut self, method: &str, args: &[Vec<u8>]) {
        let digest = blake3::hash(method.as_bytes());
        self.method_selector = u64::from_le_bytes(digest.as_bytes()[..8].try_into().unwrap());
        self.args = args.to_vec();
    }

    pub fn execute(&mut self, bytecode: &[u8], host: &mut HostContext) -> Result<Vec<u8>, VmError> {
        let instructions =
            BytecodeParser::decode(bytecode).map_err(|_| VmError::InvalidOpcode(0))?;

        self.setup_entry(&instructions)?;

        loop {
            if self.pc >= instructions.len() {
                break;
            }

            let inst = &instructions[self.pc];
            let cost = gas_cost(inst.opcode);
            if self.gas_remaining < cost {
                return Err(VmError::OutOfGas);
            }
            self.gas_remaining -= cost;

            match self.execute_instruction(inst, host)? {
                Action::Continue => {
                    self.pc += 1;
                }
                Action::Jump(addr) => {
                    self.pc = addr;
                }
                Action::Halt => break,
                Action::Return => {
                    if self.call_stack.is_empty() {
                        break;
                    }
                    let return_value = self.registers[REG_RETURN_VALUE];
                    let frame = self.call_stack.pop().unwrap();
                    self.context.call_depth -= 1;
                    self.pc = frame.return_pc;
                    self.stack.truncate(frame.stack_depth);
                    self.registers = frame.register_save;
                    self.registers[frame.return_reg] = return_value;
                    self.registers[REG_RETURN_VALUE] = return_value;
                }
            }
        }

        Ok(self.registers[REG_RETURN_VALUE].to_le_bytes().to_vec())
    }

    fn setup_entry(&mut self, instructions: &[Instruction]) -> Result<(), VmError> {
        self.registers[REG_METHOD_SELECTOR] = self.method_selector;
        self.registers[REG_ARG_COUNT] = self.args.len() as u64;

        let mut offset = ENTRY_ARGS_BASE;
        for arg in &self.args {
            self.memory
                .store(offset, &(arg.len() as u64).to_le_bytes())
                .map_err(|_| VmError::MemoryAccessOutOfBounds)?;
            offset += 8;
            self.memory
                .store(offset, arg)
                .map_err(|_| VmError::MemoryAccessOutOfBounds)?;
            offset += arg.len();
        }
        self.entry_args_end = offset;

        let _ = instructions;
        Ok(())
    }
    fn execute_instruction(
        &mut self,
        inst: &Instruction,
        host: &mut HostContext,
    ) -> Result<Action, VmError> {
        match inst.opcode {
            Opcode::NOP => Ok(Action::Continue),
            Opcode::HALT => Ok(Action::Halt),
            Opcode::REVERT => {
                self.reverted = true;
                Ok(Action::Halt)
            }
            Opcode::RET => Ok(Action::Return),
            Opcode::CALL => {
                let dst = self.get_register(0, &inst.operands)?;
                let argc = self.get_operand_value(1, &inst.operands)? as usize;
                let target = self.get_operand_value(2, &inst.operands)? as usize;

                if self.context.call_depth + 1 > MAX_CALL_DEPTH {
                    return Err(VmError::CallDepthExceeded);
                }

                self.context.call_depth += 1;
                self.call_stack.push(CallFrame {
                    return_pc: self.pc + 1,
                    memory_size: self.memory.size(),
                    stack_depth: self.stack.len(),
                    register_save: self.registers,
                    return_reg: dst,
                });
                self.registers[REG_ARG_COUNT] = argc as u64;
                Ok(Action::Jump(target))
            }

            Opcode::MOV => {
                let dst = self.get_register(0, &inst.operands)?;
                let val = self.get_operand_value(1, &inst.operands)?;
                self.registers[dst] = val;
                Ok(Action::Continue)
            }

            Opcode::PUSH => {
                let val = self.get_operand_value(0, &inst.operands)?;
                self.stack.push(val);
                if self.stack.len() > MAX_STACK_SIZE {
                    return Err(VmError::StackOverflow);
                }
                Ok(Action::Continue)
            }

            Opcode::POP => {
                let dst = self.get_register(0, &inst.operands)?;
                let val = self.stack.pop().ok_or(VmError::StackUnderflow)?;
                self.registers[dst] = val;
                Ok(Action::Continue)
            }

            Opcode::ADD => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                self.registers[dst] = a.wrapping_add(b);
                Ok(Action::Continue)
            }

            Opcode::SUB => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                self.registers[dst] = a.wrapping_sub(b);
                Ok(Action::Continue)
            }

            Opcode::MUL => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                self.registers[dst] = a.wrapping_mul(b);
                Ok(Action::Continue)
            }

            Opcode::DIV => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                if b == 0 {
                    self.reverted = true;
                    return Err(VmError::Revert("Division by zero".into()));
                }
                self.registers[dst] = a / b;
                Ok(Action::Continue)
            }

            Opcode::MOD => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                if b == 0 {
                    self.reverted = true;
                    return Err(VmError::Revert("Modulo by zero".into()));
                }
                self.registers[dst] = a % b;
                Ok(Action::Continue)
            }

            Opcode::AND => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                self.registers[dst] = a & b;
                Ok(Action::Continue)
            }

            Opcode::OR => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                self.registers[dst] = a | b;
                Ok(Action::Continue)
            }

            Opcode::XOR => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                self.registers[dst] = a ^ b;
                Ok(Action::Continue)
            }

            Opcode::NOT => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                self.registers[dst] = !a;
                Ok(Action::Continue)
            }

            Opcode::SHL => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                self.registers[dst] = a << b.min(63);
                Ok(Action::Continue)
            }

            Opcode::SHR => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                self.registers[dst] = a >> b.min(63);
                Ok(Action::Continue)
            }

            Opcode::EQ => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                self.registers[dst] = if a == b { 1 } else { 0 };
                Ok(Action::Continue)
            }

            Opcode::NE => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                self.registers[dst] = if a != b { 1 } else { 0 };
                Ok(Action::Continue)
            }

            Opcode::LT => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                self.registers[dst] = if a < b { 1 } else { 0 };
                Ok(Action::Continue)
            }

            Opcode::LE => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                self.registers[dst] = if a <= b { 1 } else { 0 };
                Ok(Action::Continue)
            }

            Opcode::GT => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                self.registers[dst] = if a > b { 1 } else { 0 };
                Ok(Action::Continue)
            }

            Opcode::GE => {
                let dst = self.get_register(0, &inst.operands)?;
                let a = self.get_operand_value(1, &inst.operands)?;
                let b = self.get_operand_value(2, &inst.operands)?;
                self.registers[dst] = if a >= b { 1 } else { 0 };
                Ok(Action::Continue)
            }

            Opcode::JMP => {
                let target = self.get_operand_value(0, &inst.operands)? as usize;
                Ok(Action::Jump(target))
            }

            Opcode::JZ => {
                let cond = self.get_register(0, &inst.operands)?;
                let target = self.get_operand_value(1, &inst.operands)? as usize;
                if self.registers[cond] == 0 {
                    Ok(Action::Jump(target))
                } else {
                    Ok(Action::Continue)
                }
            }

            Opcode::JNZ => {
                let cond = self.get_register(0, &inst.operands)?;
                let target = self.get_operand_value(1, &inst.operands)? as usize;
                if self.registers[cond] != 0 {
                    Ok(Action::Jump(target))
                } else {
                    Ok(Action::Continue)
                }
            }

            Opcode::CALLER => {
                let dst = self.get_register(0, &inst.operands)?;
                let addr = self.write_address_string(self.context.caller)?;
                self.registers[dst] = addr;
                Ok(Action::Continue)
            }

            Opcode::ADDRESS => {
                let dst = self.get_register(0, &inst.operands)?;
                let addr = self.write_address_string(self.context.contract_address)?;
                self.registers[dst] = addr;
                Ok(Action::Continue)
            }

            Opcode::BALANCE => {
                let dst = self.get_register(0, &inst.operands)?;
                self.registers[dst] = host.balance(&self.context.contract_address);
                Ok(Action::Continue)
            }

            Opcode::SLOAD => {
                let dst = self.get_register(0, &inst.operands)?;
                let key_off = self.get_operand_value(1, &inst.operands)? as usize;
                let key = self.read_string_ref(key_off)?;
                let val = host.sload(&self.context.contract_address, &key, |_k| Vec::new());
                self.memory
                    .store(0, &val)
                    .map_err(|_| VmError::MemoryAccessOutOfBounds)?;
                self.registers[dst] = val.len() as u64;
                Ok(Action::Continue)
            }

            Opcode::SSTORE => {
                let key_off = self.get_operand_value(0, &inst.operands)? as usize;
                let val_off = self.get_operand_value(1, &inst.operands)? as usize;
                let key = self.read_string_ref(key_off)?;
                let value = self.read_string_ref(val_off)?;
                host.sstore(&self.context.contract_address, &key, value);
                Ok(Action::Continue)
            }

            Opcode::SDELETE => {
                let key_off = self.get_operand_value(0, &inst.operands)? as usize;
                let key = self.read_string_ref(key_off)?;
                host.sdelete(&self.context.contract_address, &key);
                Ok(Action::Continue)
            }

            Opcode::EMIT => {
                let offset = self.get_operand_value(0, &inst.operands)? as usize;
                let len = self.get_operand_value(1, &inst.operands)? as usize;
                let data = self.memory.load(offset, len)?.to_vec();
                host.emit_event(data);
                Ok(Action::Continue)
            }

            Opcode::TRANSFER => {
                let _from = self.get_register(0, &inst.operands)?;
                let to = self.get_register(1, &inst.operands)?;
                let amount = self.get_operand_value(2, &inst.operands)?;
                let from_addr = self.context.caller;
                let mut to_bytes = [0u8; 20];
                to_bytes[..8].copy_from_slice(&self.registers[to].to_le_bytes());
                let to_addr = crate::crypto::Address::from_bytes(&to_bytes)
                    .ok_or(VmError::InvalidRegister(to as u8))?;
                if !host.transfer(&from_addr, &to_addr, amount) {
                    self.reverted = true;
                    return Err(VmError::Revert("Transfer failed".into()));
                }
                Ok(Action::Continue)
            }

            Opcode::MEMCOPY => {
                let dst = self.get_operand_value(0, &inst.operands)? as usize;
                let src = self.get_operand_value(1, &inst.operands)? as usize;
                let len = self.get_operand_value(2, &inst.operands)? as usize;
                if len == 0 {
                    return Ok(Action::Continue);
                }
                let data = self.memory.load(src, len)?.to_vec();
                self.memory.store(dst, &data)?;
                Ok(Action::Continue)
            }

            Opcode::LOAD => {
                let dst = self.get_register(0, &inst.operands)?;
                let offset = self.get_operand_value(1, &inst.operands)? as usize;
                let val = self.memory.load_u64(offset)?;
                self.registers[dst] = val;
                Ok(Action::Continue)
            }

            Opcode::STORE => {
                let src = self.get_register(0, &inst.operands)?;
                let offset = self.get_operand_value(1, &inst.operands)? as usize;
                self.memory.store_u64(offset, self.registers[src])?;
                Ok(Action::Continue)
            }

            Opcode::HASH => {
                let dst = self.get_register(0, &inst.operands)?;
                let offset = self.get_operand_value(1, &inst.operands)? as usize;
                let len = self.get_operand_value(2, &inst.operands)? as usize;
                let data = self.memory.load(offset, len)?;
                let hash = crate::crypto::hashing::Hash::from_data(data);
                self.registers[dst] = u64::from_le_bytes(hash.0[..8].try_into().unwrap());
                Ok(Action::Continue)
            }

            Opcode::PEDERSEN_COMMIT => {
                let dst = self.get_register(0, &inst.operands)?;
                let value = self.get_operand_value(1, &inst.operands)?;
                let blinding_off = self.get_operand_value(2, &inst.operands)? as usize;
                let blinding = self.read_string_ref(blinding_off)?;
                if blinding.len() != crate::crypto::zk::COMMITMENT_SIZE {
                    self.reverted = true;
                    return Err(VmError::Revert("Invalid blinding length".into()));
                }
                let mut bytes = [0u8; crate::crypto::zk::COMMITMENT_SIZE];
                bytes.copy_from_slice(&blinding);
                let commitment = crate::crypto::zk::commit(value, &bytes);
                self.registers[dst] = self.write_string_ref(&commitment)?;
                Ok(Action::Continue)
            }

            Opcode::ZK_RANGEPROOF => {
                let dst = self.get_register(0, &inst.operands)?;
                let commit_off = self.get_operand_value(1, &inst.operands)? as usize;
                let proof_off = self.get_operand_value(2, &inst.operands)? as usize;
                let commitment = self.read_string_ref(commit_off)?;
                if commitment.len() != crate::crypto::zk::COMMITMENT_SIZE {
                    self.reverted = true;
                    return Err(VmError::Revert("Invalid commitment length".into()));
                }
                let mut bytes = [0u8; crate::crypto::zk::COMMITMENT_SIZE];
                bytes.copy_from_slice(&commitment);
                let proof = self.read_string_ref(proof_off)?;
                self.registers[dst] =
                    if crate::crypto::zk::verify_range(&bytes, &proof) { 1 } else { 0 };
                Ok(Action::Continue)
            }

            _ => Err(VmError::InvalidOpcode(inst.opcode as u8)),
        }
    }

    fn get_register(&self, index: usize, operands: &[Operand]) -> Result<usize, VmError> {
        match operands.get(index) {
            Some(Operand::Register(r)) => {
                if (*r as usize) < MAX_REGISTERS {
                    Ok(*r as usize)
                } else {
                    Err(VmError::InvalidRegister(*r))
                }
            }
            _ => Err(VmError::InvalidRegister(0)),
        }
    }

    fn get_operand_value(&self, index: usize, operands: &[Operand]) -> Result<u64, VmError> {
        match operands.get(index) {
            Some(Operand::Register(r)) => {
                if (*r as usize) < MAX_REGISTERS {
                    Ok(self.registers[*r as usize])
                } else {
                    Err(VmError::InvalidRegister(*r))
                }
            }
            Some(Operand::Immediate(v)) => Ok(*v as u64),
            _ => Err(VmError::InvalidRegister(0)),
        }
    }

    fn read_string_ref(&self, offset: usize) -> Result<Vec<u8>, VmError> {
        let len_bytes = self.memory.load(offset, 8)?;
        let len = u64::from_le_bytes(len_bytes.try_into().unwrap()) as usize;
        if len > MAX_MEMORY_SIZE {
            return Err(VmError::MemoryAccessOutOfBounds);
        }
        Ok(self.memory.load(offset + 8, len)?.to_vec())
    }

    fn write_address_string(&mut self, address: crate::crypto::Address) -> Result<u64, VmError> {
        let bytes = address.to_hex();
        self.write_string_ref(bytes.as_bytes())
    }

    fn write_string_ref(&mut self, payload: &[u8]) -> Result<u64, VmError> {
        let size = 8 + payload.len();
        if self.context_top < size {
            return Err(VmError::MemoryAccessOutOfBounds);
        }
        self.context_top -= size;
        self.memory
            .store(self.context_top, &(payload.len() as u64).to_le_bytes())
            .map_err(|_| VmError::MemoryAccessOutOfBounds)?;
        self.memory
            .store(self.context_top + 8, payload)
            .map_err(|_| VmError::MemoryAccessOutOfBounds)?;
        Ok(self.context_top as u64)
    }

    pub fn gas_remaining(&self) -> u64 {
        self.gas_remaining
    }

    pub fn decode_return(&self) -> Vec<u8> {
        let r15 = self.registers[REG_RETURN_VALUE];
        let offset = r15 as usize;
        const SCRATCH_FLOOR: usize = 8192;
        if offset >= SCRATCH_FLOOR && offset + 8 <= self.memory.size() {
            let len =
                u64::from_le_bytes(self.memory.data()[offset..offset + 8].try_into().unwrap());
            if (len as usize) <= 4096 && offset + 8 + len as usize <= self.memory.size() {
                return self.memory.data()[offset + 8..offset + 8 + len as usize].to_vec();
            }
        }
        r15.to_le_bytes().to_vec()
    }

    pub fn registers(&self) -> &[u64; MAX_REGISTERS] {
        &self.registers
    }

    pub fn is_reverted(&self) -> bool {
        self.reverted
    }

    pub fn write_memory(&mut self, offset: usize, data: &[u8]) -> Result<(), VmError> {
        self.memory.store(offset, data)
    }

    pub fn memory_data(&self) -> &[u8] {
        self.memory.data()
    }
}

enum Action {
    Continue,
    Jump(usize),
    Halt,
    Return,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::bytecode::BytecodeParser;

    fn make_test_context() -> VmContext {
        VmContext {
            contract_address: crate::crypto::Address::from_hex(
                "0000000000000000000000000000000000000001",
            )
            .unwrap(),
            caller: crate::crypto::Address::from_hex("0000000000000000000000000000000000000002")
                .unwrap(),
            value: 0,
            gas_limit: 1_000_000,
            call_depth: 0,
        }
    }

    #[test]
    fn test_interpreter_halt() {
        let context = make_test_context();
        let mut interp = Interpreter::new(context);
        let bytecode = BytecodeParser::encode(&[Instruction {
            opcode: Opcode::HALT,
            operands: vec![],
        }]);
        let mut state = crate::state::State::new();
        let mut host = HostContext::new(&mut state);
        let result = interp.execute(&bytecode, &mut host).unwrap();
        assert!(result.is_empty() || result == vec![0u8; 8]);
    }

    #[test]
    fn test_interpreter_arithmetic() {
        let context = make_test_context();
        let mut interp = Interpreter::new(context);
        let bytecode = BytecodeParser::encode(&[
            Instruction {
                opcode: Opcode::MOV,
                operands: vec![Operand::Register(0), Operand::Immediate(10)],
            },
            Instruction {
                opcode: Opcode::MOV,
                operands: vec![Operand::Register(1), Operand::Immediate(20)],
            },
            Instruction {
                opcode: Opcode::ADD,
                operands: vec![
                    Operand::Register(2),
                    Operand::Register(0),
                    Operand::Register(1),
                ],
            },
            Instruction {
                opcode: Opcode::HALT,
                operands: vec![],
            },
        ]);
        let mut state = crate::state::State::new();
        let mut host = HostContext::new(&mut state);
        interp.execute(&bytecode, &mut host).unwrap();
        assert_eq!(interp.registers[2], 30);
    }

    #[test]
    fn test_interpreter_division_by_zero() {
        let context = make_test_context();
        let mut interp = Interpreter::new(context);
        let bytecode = BytecodeParser::encode(&[
            Instruction {
                opcode: Opcode::MOV,
                operands: vec![Operand::Register(0), Operand::Immediate(10)],
            },
            Instruction {
                opcode: Opcode::MOV,
                operands: vec![Operand::Register(1), Operand::Immediate(0)],
            },
            Instruction {
                opcode: Opcode::DIV,
                operands: vec![
                    Operand::Register(2),
                    Operand::Register(0),
                    Operand::Register(1),
                ],
            },
            Instruction {
                opcode: Opcode::HALT,
                operands: vec![],
            },
        ]);
        let mut state = crate::state::State::new();
        let mut host = HostContext::new(&mut state);
        let result = interp.execute(&bytecode, &mut host);
        assert!(result.is_err());
        assert!(interp.is_reverted());
    }

    #[test]
    fn test_interpreter_jump() {
        let context = make_test_context();
        let mut interp = Interpreter::new(context);
        let bytecode = BytecodeParser::encode(&[
            Instruction {
                opcode: Opcode::JMP,
                operands: vec![Operand::Immediate(3)],
            },
            Instruction {
                opcode: Opcode::NOP,
                operands: vec![],
            },
            Instruction {
                opcode: Opcode::NOP,
                operands: vec![],
            },
            Instruction {
                opcode: Opcode::MOV,
                operands: vec![Operand::Register(0), Operand::Immediate(42)],
            },
            Instruction {
                opcode: Opcode::HALT,
                operands: vec![],
            },
        ]);
        let mut state = crate::state::State::new();
        let mut host = HostContext::new(&mut state);
        interp.execute(&bytecode, &mut host).unwrap();
        assert_eq!(interp.registers[0], 42);
    }

    #[test]
    fn test_interpreter_stack() {
        let context = make_test_context();
        let mut interp = Interpreter::new(context);
        let bytecode = BytecodeParser::encode(&[
            Instruction {
                opcode: Opcode::PUSH,
                operands: vec![Operand::Immediate(100)],
            },
            Instruction {
                opcode: Opcode::PUSH,
                operands: vec![Operand::Immediate(200)],
            },
            Instruction {
                opcode: Opcode::POP,
                operands: vec![Operand::Register(0)],
            },
            Instruction {
                opcode: Opcode::HALT,
                operands: vec![],
            },
        ]);
        let mut state = crate::state::State::new();
        let mut host = HostContext::new(&mut state);
        interp.execute(&bytecode, &mut host).unwrap();
        assert_eq!(interp.registers[0], 200);
    }

    #[test]
    fn test_interpreter_call_ret() {
        let context = make_test_context();
        let mut interp = Interpreter::new(context);
        let bytecode = BytecodeParser::encode(&[
            Instruction {
                opcode: Opcode::MOV,
                operands: vec![Operand::Register(0), Operand::Immediate(7)],
            },
            Instruction {
                opcode: Opcode::CALL,
                operands: vec![
                    Operand::Register(1),
                    Operand::Immediate(1),
                    Operand::Immediate(3),
                ],
            },
            Instruction {
                opcode: Opcode::HALT,
                operands: vec![],
            },
            Instruction {
                opcode: Opcode::MOV,
                operands: vec![Operand::Register(15), Operand::Register(0)],
            },
            Instruction {
                opcode: Opcode::RET,
                operands: vec![],
            },
        ]);
        let mut state = crate::state::State::new();
        let mut host = HostContext::new(&mut state);
        let result = interp.execute(&bytecode, &mut host).unwrap();
        assert_eq!(interp.registers[1], 7);
        assert_eq!(result, vec![7, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn test_interpreter_call_depth_exceeded() {
        let context = make_test_context();
        let mut interp = Interpreter::new(context);
        let bytecode = BytecodeParser::encode(&[
            Instruction {
                opcode: Opcode::CALL,
                operands: vec![
                    Operand::Register(1),
                    Operand::Immediate(0),
                    Operand::Immediate(0),
                ],
            },
            Instruction {
                opcode: Opcode::HALT,
                operands: vec![],
            },
        ]);
        let mut state = crate::state::State::new();
        let mut host = HostContext::new(&mut state);
        let result = interp.execute(&bytecode, &mut host);
        assert!(result.is_err());
    }

    #[test]
    fn test_interpreter_emit_memory() {
        let context = make_test_context();
        let mut interp = Interpreter::new(context);
        let bytecode = BytecodeParser::encode(&[
            Instruction {
                opcode: Opcode::MOV,
                operands: vec![Operand::Register(0), Operand::Immediate(100)],
            },
            Instruction {
                opcode: Opcode::STORE,
                operands: vec![Operand::Register(0), Operand::Immediate(100)],
            },
            Instruction {
                opcode: Opcode::EMIT,
                operands: vec![Operand::Immediate(100), Operand::Immediate(8)],
            },
            Instruction {
                opcode: Opcode::HALT,
                operands: vec![],
            },
        ]);
        let mut state = crate::state::State::new();
        let mut host = HostContext::new(&mut state);
        interp.execute(&bytecode, &mut host).unwrap();
        assert_eq!(host.events.len(), 1);
        assert_eq!(host.events[0], vec![100, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn test_interpreter_storage_strings() {
        let context = make_test_context();
        let contract_addr = context.contract_address;
        let mut interp = Interpreter::new(context);
        let key_off = 0usize;
        let val_off = 16usize;
        let key = b"balance";
        let value = b"42";
        let mut bytecode = Vec::new();
        bytecode.extend_from_slice(&(key.len() as u64).to_le_bytes());
        bytecode.extend_from_slice(key);
        bytecode.extend_from_slice(&[0u8; 1]);
        bytecode.extend_from_slice(&(value.len() as u64).to_le_bytes());
        bytecode.extend_from_slice(value);
        let instructions = BytecodeParser::encode(&[
            Instruction {
                opcode: Opcode::SSTORE,
                operands: vec![
                    Operand::Immediate(key_off as i64),
                    Operand::Immediate(val_off as i64),
                ],
            },
            Instruction {
                opcode: Opcode::SLOAD,
                operands: vec![Operand::Register(0), Operand::Immediate(key_off as i64)],
            },
            Instruction {
                opcode: Opcode::HALT,
                operands: vec![],
            },
        ]);
        interp.write_memory(0, &bytecode).unwrap();
        let mut state = crate::state::State::new();
        let mut host = HostContext::new(&mut state);
        interp.execute(&instructions, &mut host).unwrap();
        assert_eq!(interp.registers[0], 2);
        let stored = state.get_storage(&contract_addr, b"balance");
        assert_eq!(stored, Some(&b"42".to_vec()));
    }

    #[test]
    fn test_interpreter_memcopy() {
        let context = make_test_context();
        let mut interp = Interpreter::new(context);
        let bytecode = BytecodeParser::encode(&[
            Instruction {
                opcode: Opcode::MOV,
                operands: vec![Operand::Register(0), Operand::Immediate(7)],
            },
            Instruction {
                opcode: Opcode::STORE,
                operands: vec![Operand::Register(0), Operand::Immediate(0)],
            },
            Instruction {
                opcode: Opcode::MOV,
                operands: vec![Operand::Register(1), Operand::Immediate(8)],
            },
            Instruction {
                opcode: Opcode::MEMCOPY,
                operands: vec![
                    Operand::Immediate(8),
                    Operand::Immediate(0),
                    Operand::Register(1),
                ],
            },
            Instruction {
                opcode: Opcode::LOAD,
                operands: vec![Operand::Register(2), Operand::Immediate(8)],
            },
            Instruction {
                opcode: Opcode::HALT,
                operands: vec![],
            },
        ]);
        let mut state = crate::state::State::new();
        let mut host = HostContext::new(&mut state);
        interp.execute(&bytecode, &mut host).unwrap();
        assert_eq!(interp.registers[2], 7);
    }

    #[test]
    fn test_interpreter_entry_point_selector() {
        let context = make_test_context();
        let mut interp = Interpreter::new(context);
        interp.set_entry_point("increment", &[b"hello".to_vec(), b"ab".to_vec()]);
        let instructions = BytecodeParser::decode(&[]).unwrap();
        interp.setup_entry(&instructions).unwrap();
        assert_eq!(interp.registers[REG_ARG_COUNT], 2);
        let mem = interp.memory_data();
        let base = ENTRY_ARGS_BASE;
        assert_eq!(&mem[base..base + 8], &(5u64).to_le_bytes());
        assert_eq!(&mem[base + 8..base + 13], b"hello");
        assert_eq!(&mem[base + 13..base + 21], &(2u64).to_le_bytes());
        assert_eq!(&mem[base + 21..base + 23], b"ab");
    }

    #[test]
    fn test_interpreter_zk_opcodes() {
        let blinding = [7u8; 32];
        let (proof, commitment) = crate::crypto::zk::prove_range(42, &blinding);
        let wrong_commitment = crate::crypto::zk::commit(43, &blinding);
        let mut tampered = proof.clone();
        tampered[0] ^= 0xFF;

        fn write_ref(mem: &mut Interpreter, offset: usize, data: &[u8]) {
            mem.write_memory(offset, &(data.len() as u64).to_le_bytes()).unwrap();
            mem.write_memory(offset + 8, data).unwrap();
        }

        const BLINDING: usize = 0x1000;
        const COMMITMENT: usize = 0x1100;
        const PROOF: usize = 0x2000;
        const TAMPERED: usize = 0x3000;
        const WRONG: usize = 0x4000;

        let context = make_test_context();
        let mut interp = Interpreter::new(context);
        write_ref(&mut interp, BLINDING, &blinding);
        write_ref(&mut interp, COMMITMENT, &commitment);
        write_ref(&mut interp, PROOF, &proof);
        write_ref(&mut interp, TAMPERED, &tampered);
        write_ref(&mut interp, WRONG, &wrong_commitment);

        let bytecode = BytecodeParser::encode(&[
            Instruction {
                opcode: Opcode::PEDERSEN_COMMIT,
                operands: vec![
                    Operand::Register(0),
                    Operand::Immediate(42),
                    Operand::Immediate(BLINDING as i64),
                ],
            },
            Instruction {
                opcode: Opcode::ZK_RANGEPROOF,
                operands: vec![
                    Operand::Register(1),
                    Operand::Immediate(COMMITMENT as i64),
                    Operand::Immediate(PROOF as i64),
                ],
            },
            Instruction {
                opcode: Opcode::ZK_RANGEPROOF,
                operands: vec![
                    Operand::Register(2),
                    Operand::Immediate(COMMITMENT as i64),
                    Operand::Immediate(TAMPERED as i64),
                ],
            },
            Instruction {
                opcode: Opcode::ZK_RANGEPROOF,
                operands: vec![
                    Operand::Register(3),
                    Operand::Immediate(WRONG as i64),
                    Operand::Immediate(PROOF as i64),
                ],
            },
            Instruction {
                opcode: Opcode::HALT,
                operands: vec![],
            },
        ]);

        let mut state = crate::state::State::new();
        let mut host = HostContext::new(&mut state);
        interp.execute(&bytecode, &mut host).unwrap();

        assert_eq!(interp.registers[1], 1, "valid proof accepted");
        assert_eq!(interp.registers[2], 0, "tampered proof rejected");
        assert_eq!(interp.registers[3], 0, "mismatched commitment rejected");

        let offset = interp.registers[0] as usize;
        let mem = interp.memory_data();
        let stored = &mem[offset + 8..offset + 8 + 32];
        assert_eq!(stored, &commitment, "PEDERSEN_COMMIT stores the right commitment");
    }

    #[test]
    fn test_interpreter_zk_invalid_blinding_reverts() {
        let context = make_test_context();
        let mut interp = Interpreter::new(context);
        interp
            .write_memory(0x2000, &(31u64).to_le_bytes())
            .unwrap();
        interp.write_memory(0x2008, &[1u8; 31]).unwrap();
        let bytecode = BytecodeParser::encode(&[Instruction {
            opcode: Opcode::PEDERSEN_COMMIT,
            operands: vec![
                Operand::Register(0),
                Operand::Immediate(1),
                Operand::Immediate(0x2000),
            ],
        }]);
        let mut state = crate::state::State::new();
        let mut host = HostContext::new(&mut state);
        let result = interp.execute(&bytecode, &mut host);
        assert!(result.is_err());
        assert!(interp.is_reverted());
    }
}
