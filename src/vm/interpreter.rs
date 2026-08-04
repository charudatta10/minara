use crate::vm::bytecode::{BytecodeParser, Instruction, Opcode, Operand};
use crate::vm::gas::gas_cost;
use crate::vm::host::HostContext;
use crate::vm::memory::Memory;
use crate::vm::{VmContext, VmError, MAX_REGISTERS, MAX_STACK_SIZE};

pub struct Interpreter {
    registers: [u64; MAX_REGISTERS],
    stack: Vec<u64>,
    memory: Memory,
    pc: usize,
    gas_remaining: u64,
    context: VmContext,
    call_stack: Vec<CallFrame>,
    reverted: bool,
}

struct CallFrame {
    return_pc: usize,
    memory_size: usize,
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
        }
    }

    pub fn execute(
        &mut self,
        bytecode: &[u8],
        host: &mut HostContext,
    ) -> Result<Vec<u8>, VmError> {
        let instructions = BytecodeParser::decode(bytecode)
            .map_err(|_| VmError::InvalidOpcode(0))?;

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
                Action::Return(value) => {
                    if self.call_stack.is_empty() {
                        return Ok(value);
                    }
                    let frame = self.call_stack.pop().unwrap();
                    self.pc = frame.return_pc;
                    self.memory.clear();
                    self.memory.store(0, &value).map_err(|_| VmError::MemoryAccessOutOfBounds)?;
                }
            }
        }

        Ok(vec![])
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
                let caller_bytes = self.context.caller.as_bytes();
                let mut val = [0u8; 8];
                val[..8].copy_from_slice(&caller_bytes[..8]);
                self.registers[dst] = u64::from_le_bytes(val);
                Ok(Action::Continue)
            }

            Opcode::ADDRESS => {
                let dst = self.get_register(0, &inst.operands)?;
                let addr_bytes = self.context.contract_address.as_bytes();
                let mut val = [0u8; 8];
                val[..8].copy_from_slice(&addr_bytes[..8]);
                self.registers[dst] = u64::from_le_bytes(val);
                Ok(Action::Continue)
            }

            Opcode::BALANCE => {
                let dst = self.get_register(0, &inst.operands)?;
                let addr_bytes = self.context.contract_address.as_bytes();
                let mut full_addr = [0u8; 20];
                full_addr[..8].copy_from_slice(&addr_bytes[..8]);
                let addr = crate::crypto::Address::from_bytes(&full_addr)
                    .ok_or(VmError::InvalidRegister(0))?;
                self.registers[dst] = host.balance(&addr);
                Ok(Action::Continue)
            }

            Opcode::SLOAD => {
                let dst = self.get_register(0, &inst.operands)?;
                let key = self.registers[dst].to_le_bytes();
                let val = host.sload(
                    &self.context.contract_address,
                    &key,
                    |_k| vec![0u8; 8],
                );
                if val.len() >= 8 {
                    self.registers[dst] = u64::from_le_bytes(val[..8].try_into().unwrap());
                }
                Ok(Action::Continue)
            }

            Opcode::SSTORE => {
                let key_reg = self.get_register(0, &inst.operands)?;
                let val = self.get_operand_value(1, &inst.operands)?;
                let key = self.registers[key_reg].to_le_bytes();
                host.sstore(
                    &self.context.contract_address,
                    &key,
                    val.to_le_bytes().to_vec(),
                );
                Ok(Action::Continue)
            }

            Opcode::EMIT => {
                let src = self.get_register(0, &inst.operands)?;
                let data = self.registers[src].to_le_bytes().to_vec();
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
                let src = self.get_register(1, &inst.operands)?;
                let data = self.registers[src].to_le_bytes();
                let hash = crate::crypto::hashing::Hash::from_data(&data);
                self.registers[dst] = u64::from_le_bytes(hash.0[..8].try_into().unwrap());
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

    pub fn gas_remaining(&self) -> u64 {
        self.gas_remaining
    }

    pub fn is_reverted(&self) -> bool {
        self.reverted
    }
}

enum Action {
    Continue,
    Jump(usize),
    Halt,
    Return(Vec<u8>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::bytecode::BytecodeParser;

    fn make_test_context() -> VmContext {
        VmContext {
            contract_address: crate::crypto::Address::from_hex("0000000000000000000000000000000000000001").unwrap(),
            caller: crate::crypto::Address::from_hex("0000000000000000000000000000000000000002").unwrap(),
            value: 0,
            gas_limit: 1_000_000,
            call_depth: 0,
        }
    }

    #[test]
    fn test_interpreter_halt() {
        let context = make_test_context();
        let mut interp = Interpreter::new(context);
        let bytecode = BytecodeParser::encode(&[
            Instruction { opcode: Opcode::HALT, operands: vec![] },
        ]);
        let mut state = crate::state::State::new();
        let mut host = HostContext::new(&mut state);
        let result = interp.execute(&bytecode, &mut host).unwrap();
        assert!(result.is_empty());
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
                operands: vec![Operand::Register(2), Operand::Register(0), Operand::Register(1)],
            },
            Instruction { opcode: Opcode::HALT, operands: vec![] },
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
                operands: vec![Operand::Register(2), Operand::Register(0), Operand::Register(1)],
            },
            Instruction { opcode: Opcode::HALT, operands: vec![] },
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
            Instruction { opcode: Opcode::NOP, operands: vec![] },
            Instruction { opcode: Opcode::NOP, operands: vec![] },
            Instruction {
                opcode: Opcode::MOV,
                operands: vec![Operand::Register(0), Operand::Immediate(42)],
            },
            Instruction { opcode: Opcode::HALT, operands: vec![] },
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
            Instruction { opcode: Opcode::HALT, operands: vec![] },
        ]);
        let mut state = crate::state::State::new();
        let mut host = HostContext::new(&mut state);
        interp.execute(&bytecode, &mut host).unwrap();
        assert_eq!(interp.registers[0], 200);
    }
}
