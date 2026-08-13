pub mod assembler;
pub mod lua;

pub use assembler::*;
pub use lua::compile as compile_lua;

pub fn compile_lua_file(file_path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let source = std::fs::read_to_string(file_path)?;
    let bytecode = compile_lua(&source)?;
    let bin_path = file_path.replace(".lua", ".bin");
    std::fs::write(&bin_path, &bytecode)?;
    println!(
        "Compiled {} -> {} ({} bytes)",
        file_path,
        bin_path,
        bytecode.len()
    );
    Ok(())
}

#[cfg(feature = "native")]
pub fn contract_info(address: &str) -> Result<(), Box<dyn std::error::Error>> {
    let contract = Address::from_hex(address).ok_or("Invalid contract address")?;
    let chain = crate::blockchain::chain::Chain::open()?;
    let code = chain
        .state
        .get_code(&contract)
        .cloned()
        .ok_or("Contract not found")?;
    let deployer = chain
        .state
        .get_storage(&contract, b"_deployer")
        .cloned()
        .and_then(|d| Address::from_bytes(&d))
        .map(|a| a.to_hex())
        .unwrap_or_else(|| "unknown".to_string());
    let nonce = chain
        .state
        .get_storage(&contract, b"_nonce")
        .cloned()
        .map(|n| u64::from_le_bytes(n.as_slice().try_into().unwrap_or([0u8; 8])))
        .unwrap_or(0);
    println!("Contract {}", contract);
    println!("  Code Size: {} bytes", code.len());
    println!("  Code Hash: {}", chain.state.get_code_hash(&contract));
    println!("  Deployer:  {}", deployer);
    println!("  Deploy Nonce: {}", nonce);
    let storage = chain.state.contract_storage();
    let keys = storage.get(&contract).map(|m| m.len()).unwrap_or(0);
    println!("  Storage Entries: {}", keys);
    Ok(())
}

#[cfg(feature = "native")]
pub fn contract_storage(address: &str) -> Result<(), Box<dyn std::error::Error>> {
    let contract = Address::from_hex(address).ok_or("Invalid contract address")?;
    let chain = crate::blockchain::chain::Chain::open()?;
    let storage = chain.state.contract_storage();
    match storage.get(&contract) {
        Some(entries) => {
            println!("Contract storage for {}", contract);
            let mut keys: Vec<&Vec<u8>> = entries.keys().collect();
            keys.sort();
            for key in keys {
                let value = &entries[key];
                let key_str = String::from_utf8_lossy(key);
                let value_str = String::from_utf8_lossy(value);
                let suffix = if value.len() <= 8 {
                    let num = u64::from_le_bytes(value.clone().try_into().unwrap_or([0u8; 8]));
                    format!("  num: {}", num)
                } else {
                    String::new()
                };
                println!(
                    "  {} = {:?} (hex: {}){}",
                    key_str,
                    value_str,
                    value.iter().map(|b| format!("{:02x}", b)).collect::<String>(),
                    suffix
                );
            }
        }
        None => println!("No storage entries for {}", contract),
    }
    Ok(())
}

#[cfg(feature = "native")]
pub fn contract_events(height: Option<u64>) -> Result<(), Box<dyn std::error::Error>> {
    let chain = crate::blockchain::chain::Chain::open()?;
    match height {
        Some(h) => {
            let events = chain.storage.get_events_by_height(h)?;
            print_events(&events);
        }
        None => {
            for h in 0..=chain.height {
                let events = chain.storage.get_events_by_height(h)?;
                if !events.is_empty() {
                    println!("Block #{}:", h);
                    print_events(&events);
                }
            }
        }
    }
    Ok(())
}

#[cfg(feature = "native")]
fn print_events(events: &[(crate::crypto::Address, Vec<u8>)]) {
    for (address, data) in events {
        let mut items = Vec::new();
        let mut offset = 0usize;
        while offset + 8 <= data.len() {
            let len =
                u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap()) as usize;
            if offset + 8 + len > data.len() {
                break;
            }
            let payload = &data[offset + 8..offset + 8 + len];
            items.push(String::from_utf8_lossy(payload).to_string());
            offset += 8 + len;
        }
        println!("  {}: {}", address, items.join(", "));
    }
}

#[cfg(feature = "native")]
use crate::blockchain::chain::Chain;
#[cfg(feature = "native")]
use crate::blockchain::transaction::{Payload, Transaction};
#[cfg(feature = "native")]
use crate::crypto::signatures::SecretKey;
#[cfg(feature = "native")]
use crate::crypto::Address;

pub fn assemble(file_path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let source = std::fs::read_to_string(file_path)?;
    let bytecode = Assembler::assemble(&source)?;
    let bin_path = file_path.replace(".asm", ".bin");
    std::fs::write(&bin_path, &bytecode)?;
    println!(
        "Assembled {} -> {} ({} bytes)",
        file_path,
        bin_path,
        bytecode.len()
    );
    Ok(())
}

pub fn disassemble(file_path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let bytecode = std::fs::read(file_path)?;
    let output = crate::vm::bytecode::disassemble(&bytecode)?;
    println!("{}", output);
    Ok(())
}

#[cfg(feature = "native")]
pub fn deploy(file_path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let bytecode = std::fs::read(file_path)?;

    let key_file = crate::blockchain::chain::data_dir().join("validator.key");
    let key_hex = std::fs::read_to_string(&key_file)?;
    let secret = SecretKey::from_hex(key_hex.trim()).ok_or("Invalid validator key")?;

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

    let contract_addr = crate::blockchain::chain::derive_contract_address(&sender, nonce);
    println!("Contract address: {}", contract_addr);

    Ok(())
}

#[cfg(feature = "native")]
pub fn call(
    contract_addr: &str,
    method: &str,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let contract = Address::from_hex(contract_addr).ok_or("Invalid contract address")?;

    let key_file = crate::blockchain::chain::data_dir().join("validator.key");
    let key_hex = std::fs::read_to_string(&key_file)?;
    let secret = SecretKey::from_hex(key_hex.trim()).ok_or("Invalid validator key")?;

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
    let result = chain.take_last_result();
    let block = chain.produce_block(vec![tx], &secret)?;

    println!("Contract called in block #{}", block.header.height);
    if let Some(result) = result {
        if result.status == 1 {
            let data = &result.data;
            if data.len() == 8 {
                let num = u64::from_le_bytes(data.clone().try_into().unwrap());
                if !data.iter().all(|b| *b == 0) {
                    println!("  Return: {}", num);
                }
            }
            let text = String::from_utf8_lossy(data);
            if !text.is_empty() && !text.bytes().all(|b| b.is_ascii_control()) {
                println!("  Return: {}", text);
            }
            println!("  Gas used: {}", result.gas_used);
        }
    }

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
