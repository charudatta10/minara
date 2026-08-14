use crate::vm::bytecode::{BytecodeParser, Instruction, Opcode, Operand};
use std::collections::HashMap;

pub struct Assembler;

impl Assembler {
    pub fn assemble(source: &str) -> Result<Vec<u8>, String> {
        let mut labels: HashMap<String, usize> = HashMap::new();
        let mut instructions: Vec<Instruction> = Vec::new();

        for line in source.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            if let Some(rest) = line.strip_suffix(':') {
                let label = rest.trim().to_string();
                labels.insert(label, instructions.len());
                continue;
            }

            let inst = Self::parse_instruction(line)?;
            instructions.push(inst);
        }

        for inst in &mut instructions {
            for op in &mut inst.operands {
                if let Operand::Label(name) = op {
                    let target = labels
                        .get(name)
                        .ok_or_else(|| format!("Unknown label: {}", name))?;
                    *op = Operand::Immediate(*target as i64);
                }
            }
        }

        Ok(BytecodeParser::encode(&instructions))
    }

    fn parse_instruction(line: &str) -> Result<Instruction, String> {
        let parts: Vec<&str> = line.splitn(2, ' ').collect();
        let opcode_str = parts[0].to_uppercase();
        let operands_str = parts.get(1).unwrap_or(&"").trim();

        let opcode = match opcode_str.as_str() {
            "NOP" => Opcode::NOP,
            "MOV" => Opcode::MOV,
            "LOAD" => Opcode::LOAD,
            "STORE" => Opcode::STORE,
            "ADD" => Opcode::ADD,
            "SUB" => Opcode::SUB,
            "MUL" => Opcode::MUL,
            "DIV" => Opcode::DIV,
            "MOD" => Opcode::MOD,
            "AND" => Opcode::AND,
            "OR" => Opcode::OR,
            "XOR" => Opcode::XOR,
            "NOT" => Opcode::NOT,
            "SHL" => Opcode::SHL,
            "SHR" => Opcode::SHR,
            "EQ" => Opcode::EQ,
            "NE" => Opcode::NE,
            "LT" => Opcode::LT,
            "LE" => Opcode::LE,
            "GT" => Opcode::GT,
            "GE" => Opcode::GE,
            "JMP" => Opcode::JMP,
            "JZ" => Opcode::JZ,
            "JNZ" => Opcode::JNZ,
            "CALL" => Opcode::CALL,
            "RET" => Opcode::RET,
            "PUSH" => Opcode::PUSH,
            "POP" => Opcode::POP,
            "SLOAD" => Opcode::SLOAD,
            "SSTORE" => Opcode::SSTORE,
            "SDELETE" => Opcode::SDELETE,
            "CALLER" => Opcode::CALLER,
            "ADDRESS" => Opcode::ADDRESS,
            "BALANCE" => Opcode::BALANCE,
            "TRANSFER" => Opcode::TRANSFER,
            "CONTRACTCALL" => Opcode::CONTRACTCALL,
            "HASH" => Opcode::HASH,
            "VERIFY" => Opcode::VERIFY,
            "PEDERSEN_COMMIT" => Opcode::PEDERSEN_COMMIT,
            "ZK_RANGEPROOF" => Opcode::ZK_RANGEPROOF,
            "EMIT" => Opcode::EMIT,
            "MEMCOPY" => Opcode::MEMCOPY,
            "HALT" => Opcode::HALT,
            "REVERT" => Opcode::REVERT,
            _ => return Err(format!("Unknown opcode: {}", opcode_str)),
        };

        let operands = if operands_str.is_empty() {
            Vec::new()
        } else {
            Self::parse_operands(operands_str)?
        };

        Ok(Instruction { opcode, operands })
    }

    fn parse_operands(operands_str: &str) -> Result<Vec<Operand>, String> {
        let mut operands = Vec::new();
        for part in operands_str.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }

            if part.starts_with('R') || part.starts_with('r') {
                let num: u8 = part[1..]
                    .parse()
                    .map_err(|_| format!("Invalid register: {}", part))?;
                if num >= 16 {
                    return Err(format!("Register out of range: {}", num));
                }
                operands.push(Operand::Register(num));
            } else if let Ok(val) = part.parse::<i64>() {
                operands.push(Operand::Immediate(val));
            } else if let Some(hex) = part.strip_prefix("0x") {
                let val =
                    u64::from_str_radix(hex, 16).map_err(|_| format!("Invalid hex: {}", part))?;
                operands.push(Operand::Immediate(val as i64));
            } else {
                operands.push(Operand::Label(part.to_string()));
            }
        }
        Ok(operands)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_assemble_halt() {
        let bytecode = Assembler::assemble("HALT").unwrap();
        assert_eq!(bytecode, vec![0xF0]);
    }

    #[test]
    fn test_assemble_mov() {
        let bytecode = Assembler::assemble("MOV R0, 42").unwrap();
        assert!(!bytecode.is_empty());
        assert_eq!(bytecode[0], 0x01);
    }

    #[test]
    fn test_assemble_add() {
        let bytecode = Assembler::assemble("ADD R0, R1, R2").unwrap();
        assert!(!bytecode.is_empty());
        assert_eq!(bytecode[0], 0x04);
    }

    #[test]
    fn test_assemble_with_labels() {
        let source = r#"
JMP end
MOV R0, 1
end:
    HALT
"#;
        let bytecode = Assembler::assemble(source).unwrap();
        assert!(!bytecode.is_empty());
    }

    #[test]
    fn test_assemble_comments() {
        let source = "# This is a comment\nHALT\n# Another comment";
        let bytecode = Assembler::assemble(source).unwrap();
        assert_eq!(bytecode, vec![0xF0]);
    }

    #[test]
    fn test_assemble_unknown_opcode() {
        assert!(Assembler::assemble("INVALID").is_err());
    }

    #[test]
    fn test_assemble_hex_immediate() {
        let bytecode = Assembler::assemble("MOV R0, 0xFF").unwrap();
        assert!(!bytecode.is_empty());
    }
}
