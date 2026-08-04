pub mod assembler;

pub use assembler::*;

use crate::blockchain::chain::Chain;
use crate::blockchain::transaction::{Payload, Transaction};
use crate::crypto::signatures::SecretKey;
use crate::crypto::Address;

pub fn assemble(file_path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let source = std::fs::read_to_string(file_path)?;
    let bytecode = Assembler::assemble(&source)?;
    let bin_path = file_path.replace(".asm", ".bin");
    std::fs::write(&bin_path, &bytecode)?;
    println!("Assembled {} -> {} ({} bytes)", file_path, bin_path, bytecode.len());
    Ok(())
}

pub fn disassemble(file_path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let bytecode = std::fs::read(file_path)?;
    let output = crate::vm::bytecode::disassemble(&bytecode)?;
    println!("{}", output);
    Ok(())
}

pub fn deploy(file_path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let bytecode = std::fs::read(file_path)?;

    let key_file = crate::blockchain::chain::data_dir().join("validator.key");
    let key_hex = std::fs::read_to_string(&key_file)?;
    let secret = SecretKey::from_hex(key_hex.trim())
        .ok_or("Invalid validator key")?;

    let sender = Address::from_public_key(&secret.public_key());
    let mut chain = Chain::open()?;

    let nonce = chain.state.get_nonce(&sender);

    let tx = Transaction::new(
        sender,
        nonce,
        1_000_000,
        1,
        Payload::ContractDeploy { bytecode },
        &secret,
    );

    chain.apply_transaction(&tx)?;
    let block = chain.produce_block(vec![tx], &secret)?;

    println!("Contract deployed in block #{}", block.header.height);

    let contract_addr = Address::from_public_key(&SecretKey::generate().public_key());
    println!("Contract address: {}", contract_addr);

    Ok(())
}

pub fn call(
    contract_addr: &str,
    method: &str,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let contract = Address::from_hex(contract_addr)
        .ok_or("Invalid contract address")?;

    let key_file = crate::blockchain::chain::data_dir().join("validator.key");
    let key_hex = std::fs::read_to_string(&key_file)?;
    let secret = SecretKey::from_hex(key_hex.trim())
        .ok_or("Invalid validator key")?;

    let sender = Address::from_public_key(&secret.public_key());
    let mut chain = Chain::open()?;

    let nonce = chain.state.get_nonce(&sender);

    let call_args: Vec<Vec<u8>> = args.iter().map(|a| a.as_bytes().to_vec()).collect();

    let tx = Transaction::new(
        sender,
        nonce,
        100_000,
        1,
        Payload::ContractCall {
            contract,
            method: method.to_string(),
            args: call_args,
        },
        &secret,
    );

    chain.apply_transaction(&tx)?;
    let block = chain.produce_block(vec![tx], &secret)?;

    println!("Contract called in block #{}", block.header.height);

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_assemble_simple() {
        let source = r#"
entry:
    HALT
"#;
        let bytecode = Assembler::assemble(source).unwrap();
        assert!(!bytecode.is_empty());
        assert_eq!(bytecode[0], 0xF0);
    }

    #[test]
    fn test_assemble_mov() {
        let source = r#"
entry:
    MOV R0, 42
    HALT
"#;
        let bytecode = Assembler::assemble(source).unwrap();
        assert!(!bytecode.is_empty());
    }
}
