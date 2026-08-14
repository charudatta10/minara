#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::upper_case_acronyms)]
#[allow(non_camel_case_types)]
pub enum Opcode {
    NOP = 0x00,
    MOV = 0x01,
    LOAD = 0x02,
    STORE = 0x03,
    ADD = 0x04,
    SUB = 0x05,
    MUL = 0x06,
    DIV = 0x07,
    MOD = 0x08,
    AND = 0x09,
    OR = 0x0A,
    XOR = 0x0B,
    NOT = 0x0C,
    SHL = 0x0D,
    SHR = 0x0E,
    EQ = 0x10,
    NE = 0x11,
    LT = 0x12,
    LE = 0x13,
    GT = 0x14,
    GE = 0x15,
    JMP = 0x20,
    JZ = 0x21,
    JNZ = 0x22,
    CALL = 0x30,
    RET = 0x31,
    PUSH = 0x40,
    POP = 0x41,
    SLOAD = 0x50,
    SSTORE = 0x51,
    SDELETE = 0x52,
    CALLER = 0x60,
    ADDRESS = 0x61,
    BALANCE = 0x62,
    TRANSFER = 0x70,
    CONTRACTCALL = 0x71,
    HASH = 0x80,
    VERIFY = 0x81,
    PEDERSEN_COMMIT = 0x82,
    ZK_RANGEPROOF = 0x83,
    EMIT = 0x90,
    MEMCOPY = 0x93,
    HALT = 0xF0,
    REVERT = 0xF1,
}

impl Opcode {
    pub fn from_u8(val: u8) -> Option<Self> {
        match val {
            0x00 => Some(Opcode::NOP),
            0x01 => Some(Opcode::MOV),
            0x02 => Some(Opcode::LOAD),
            0x03 => Some(Opcode::STORE),
            0x04 => Some(Opcode::ADD),
            0x05 => Some(Opcode::SUB),
            0x06 => Some(Opcode::MUL),
            0x07 => Some(Opcode::DIV),
            0x08 => Some(Opcode::MOD),
            0x09 => Some(Opcode::AND),
            0x0A => Some(Opcode::OR),
            0x0B => Some(Opcode::XOR),
            0x0C => Some(Opcode::NOT),
            0x0D => Some(Opcode::SHL),
            0x0E => Some(Opcode::SHR),
            0x10 => Some(Opcode::EQ),
            0x11 => Some(Opcode::NE),
            0x12 => Some(Opcode::LT),
            0x13 => Some(Opcode::LE),
            0x14 => Some(Opcode::GT),
            0x15 => Some(Opcode::GE),
            0x20 => Some(Opcode::JMP),
            0x21 => Some(Opcode::JZ),
            0x22 => Some(Opcode::JNZ),
            0x30 => Some(Opcode::CALL),
            0x31 => Some(Opcode::RET),
            0x40 => Some(Opcode::PUSH),
            0x41 => Some(Opcode::POP),
            0x50 => Some(Opcode::SLOAD),
            0x51 => Some(Opcode::SSTORE),
            0x52 => Some(Opcode::SDELETE),
            0x60 => Some(Opcode::CALLER),
            0x61 => Some(Opcode::ADDRESS),
            0x62 => Some(Opcode::BALANCE),
            0x70 => Some(Opcode::TRANSFER),
            0x71 => Some(Opcode::CONTRACTCALL),
            0x80 => Some(Opcode::HASH),
            0x81 => Some(Opcode::VERIFY),
            0x82 => Some(Opcode::PEDERSEN_COMMIT),
            0x83 => Some(Opcode::ZK_RANGEPROOF),
            0x90 => Some(Opcode::EMIT),
            0x93 => Some(Opcode::MEMCOPY),
            0xF0 => Some(Opcode::HALT),
            0xF1 => Some(Opcode::REVERT),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Operand {
    Register(u8),
    Immediate(i64),
    Label(String),
}

#[derive(Debug, Clone)]
pub struct Instruction {
    pub opcode: Opcode,
    pub operands: Vec<Operand>,
}

const REG_PREFIX: u8 = 0x80;

pub struct BytecodeParser;

impl BytecodeParser {
    pub fn encode(instructions: &[Instruction]) -> Vec<u8> {
        let mut output = Vec::new();
        for inst in instructions {
            output.push(inst.opcode as u8);
            for operand in &inst.operands {
                match operand {
                    Operand::Register(r) => {
                        output.push(REG_PREFIX | r);
                    }
                    Operand::Immediate(val) => {
                        output.push(0x00);
                        output.extend_from_slice(&val.to_le_bytes());
                    }
                    Operand::Label(_) => {
                        output.push(0x00);
                        output.extend_from_slice(&0i64.to_le_bytes());
                    }
                }
            }
        }
        output
    }

    pub fn decode(bytes: &[u8]) -> Result<Vec<Instruction>, String> {
        let mut instructions = Vec::new();
        let mut pos = 0;

        while pos < bytes.len() {
            let opcode = Opcode::from_u8(bytes[pos])
                .ok_or_else(|| format!("Invalid opcode: {:#04x}", bytes[pos]))?;
            pos += 1;

            let operand_count = Self::operand_count(opcode);
            let mut operands = Vec::new();

            for _ in 0..operand_count {
                if pos >= bytes.len() {
                    return Err("Unexpected end of bytecode".into());
                }
                if bytes[pos] & REG_PREFIX != 0 {
                    let reg = bytes[pos] & 0x0F;
                    operands.push(Operand::Register(reg));
                    pos += 1;
                } else {
                    pos += 1;
                    if pos + 8 > bytes.len() {
                        return Err("Unexpected end of bytecode for immediate".into());
                    }
                    let val = i64::from_le_bytes(bytes[pos..pos + 8].try_into().unwrap());
                    operands.push(Operand::Immediate(val));
                    pos += 8;
                }
            }

            instructions.push(Instruction { opcode, operands });
        }

        Ok(instructions)
    }

    fn operand_count(opcode: Opcode) -> usize {
        match opcode {
            Opcode::NOP | Opcode::RET | Opcode::HALT | Opcode::REVERT => 0,
            Opcode::CALLER | Opcode::ADDRESS | Opcode::BALANCE => 1,
            Opcode::JMP => 1,
            Opcode::JZ | Opcode::JNZ => 2,
            Opcode::PUSH | Opcode::POP => 1,
            Opcode::SLOAD => 2,
            Opcode::SSTORE => 2,
            Opcode::SDELETE => 1,
            Opcode::HASH => 3,
            Opcode::VERIFY | Opcode::EMIT => 2,
            Opcode::PEDERSEN_COMMIT => 3,
            Opcode::ZK_RANGEPROOF => 3,
            Opcode::MEMCOPY => 3,
            Opcode::MOV | Opcode::LOAD | Opcode::STORE => 2,
            Opcode::ADD | Opcode::SUB | Opcode::MUL | Opcode::DIV | Opcode::MOD => 3,
            Opcode::AND | Opcode::OR | Opcode::XOR | Opcode::NOT | Opcode::SHL | Opcode::SHR => 3,
            Opcode::EQ | Opcode::NE | Opcode::LT | Opcode::LE | Opcode::GT | Opcode::GE => 3,
            Opcode::CALL | Opcode::CONTRACTCALL => 3,
            Opcode::TRANSFER => 3,
        }
    }
}

pub fn disassemble(bytecode: &[u8]) -> Result<String, String> {
    let instructions = BytecodeParser::decode(bytecode)?;
    let mut output = String::new();

    for (i, inst) in instructions.iter().enumerate() {
        output.push_str(&format!("{:04x}: {:?} ", i, inst.opcode));
        for (j, op) in inst.operands.iter().enumerate() {
            if j > 0 {
                output.push_str(", ");
            }
            match op {
                Operand::Register(r) => output.push_str(&format!("R{}", r)),
                Operand::Immediate(v) => output.push_str(&format!("{}", v)),
                Operand::Label(l) => output.push_str(l),
            }
        }
        output.push('\n');
    }

    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_opcode_conversion() {
        assert_eq!(Opcode::from_u8(0x00), Some(Opcode::NOP));
        assert_eq!(Opcode::from_u8(0xF0), Some(Opcode::HALT));
        assert_eq!(Opcode::from_u8(0xFF), None);
    }

    #[test]
    fn test_encode_decode_roundtrip() {
        let instructions = vec![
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
        ];

        let encoded = BytecodeParser::encode(&instructions);
        let decoded = BytecodeParser::decode(&encoded).unwrap();

        assert_eq!(decoded.len(), 3);
        assert_eq!(decoded[0].opcode, Opcode::NOP);
        assert_eq!(decoded[0].operands.len(), 0);
        assert_eq!(decoded[1].opcode, Opcode::MOV);
        assert_eq!(decoded[1].operands.len(), 2);
        assert_eq!(decoded[1].operands[0], Operand::Register(0));
        assert_eq!(decoded[1].operands[1], Operand::Immediate(42));
        assert_eq!(decoded[2].opcode, Opcode::HALT);
    }

    #[test]
    fn test_encode_decode_register_operands() {
        let instructions = vec![Instruction {
            opcode: Opcode::ADD,
            operands: vec![
                Operand::Register(0),
                Operand::Register(1),
                Operand::Register(2),
            ],
        }];

        let encoded = BytecodeParser::encode(&instructions);
        let decoded = BytecodeParser::decode(&encoded).unwrap();

        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].opcode, Opcode::ADD);
        assert_eq!(decoded[0].operands[0], Operand::Register(0));
        assert_eq!(decoded[0].operands[1], Operand::Register(1));
        assert_eq!(decoded[0].operands[2], Operand::Register(2));
    }

    #[test]
    fn test_disassemble() {
        let instructions = vec![
            Instruction {
                opcode: Opcode::NOP,
                operands: vec![],
            },
            Instruction {
                opcode: Opcode::HALT,
                operands: vec![],
            },
        ];
        let bytecode = BytecodeParser::encode(&instructions);
        let result = disassemble(&bytecode).unwrap();
        assert!(result.contains("NOP"));
        assert!(result.contains("HALT"));
    }

    #[test]
    fn test_decode_invalid_opcode() {
        let result = BytecodeParser::decode(&[0xFF]);
        assert!(result.is_err());
    }

    #[test]
    fn test_decode_truncated() {
        let result = BytecodeParser::decode(&[0x01, 0x80]);
        assert!(result.is_err());
    }
}
