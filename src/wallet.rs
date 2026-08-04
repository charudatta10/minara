use crate::blockchain::chain::{self, Chain};
use crate::blockchain::transaction::{Payload, Transaction};
use crate::crypto::signatures::SecretKey;
use crate::crypto::Address;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize)]
struct WalletEntry {
    name: String,
    address: String,
    #[serde(skip_serializing)]
    secret_key: String,
}

fn wallets_path() -> PathBuf {
    chain::data_dir().join("wallets.json")
}

fn load_wallets() -> Vec<WalletEntry> {
    let path = wallets_path();
    if !path.exists() {
        return Vec::new();
    }
    let data = std::fs::read_to_string(&path).unwrap_or_default();
    serde_json::from_str(&data).unwrap_or_default()
}

fn save_wallets(wallets: &[WalletEntry]) -> Result<(), Box<dyn std::error::Error>> {
    let path = wallets_path();
    let data = serde_json::to_string_pretty(wallets)?;
    std::fs::write(&path, data)?;
    Ok(())
}

pub fn create_wallet() -> Result<(), Box<dyn std::error::Error>> {
    let secret = SecretKey::generate();
    let public = secret.public_key();
    let address = Address::from_public_key(&public);

    let wallets = load_wallets();
    let name = format!("wallet_{}", wallets.len());

    let entry = WalletEntry {
        name: name.clone(),
        address: address.to_hex(),
        secret_key: secret.to_hex(),
    };

    let mut wallets = wallets;
    wallets.push(entry);
    save_wallets(&wallets)?;

    println!("Wallet created:");
    println!("  Name: {}", name);
    println!("  Address: {}", address);

    Ok(())
}

pub fn list_wallets() -> Result<(), Box<dyn std::error::Error>> {
    let wallets = load_wallets();
    if wallets.is_empty() {
        println!("No wallets found.");
        return Ok(());
    }

    println!("Wallets:");
    for w in &wallets {
        println!("  {} - {}", w.name, w.address);
    }
    Ok(())
}

pub fn show_balance(address: &str) -> Result<(), Box<dyn std::error::Error>> {
    let addr = Address::from_hex(address)
        .ok_or("Invalid address")?;
    let chain = Chain::open()?;
    let balance = chain.state.get_balance(&addr);
    println!("Balance of {}: {} tokens", address, balance);
    Ok(())
}

pub fn send(to: &str, amount: u64) -> Result<(), Box<dyn std::error::Error>> {
    let to_addr = Address::from_hex(to)
        .ok_or("Invalid recipient address")?;

    let wallets = load_wallets();
    let wallet = wallets.first()
        .ok_or("No wallets found. Create one first with 'microchain wallet new'")?;

    let secret = SecretKey::from_hex(&wallet.secret_key)
        .ok_or("Invalid wallet key")?;

    let from_addr = Address::from_public_key(&secret.public_key());
    let mut chain = Chain::open()?;

    let nonce = chain.state.get_nonce(&from_addr);
    let tx = Transaction::new(
        from_addr,
        nonce,
        21000,
        1,
        Payload::Transfer { to: to_addr, amount },
        &secret,
    );

    chain.apply_transaction(&tx)?;
    let block = chain.produce_block(vec![tx.clone()], &secret)?;

    println!("Transaction sent:");
    println!("  From: {}", from_addr);
    println!("  To: {}", to_addr);
    println!("  Amount: {} tokens", amount);
    println!("  Block: #{}", block.header.height);
    println!("  Tx Hash: {}", tx.hash());

    Ok(())
}

pub fn get_default_wallet_secret() -> Result<SecretKey, Box<dyn std::error::Error>> {
    let key_file = chain::data_dir().join("validator.key");
    if key_file.exists() {
        let key_hex = std::fs::read_to_string(&key_file)?;
        SecretKey::from_hex(key_hex.trim())
            .ok_or("Invalid validator key".into())
    } else {
        Err("No validator key found".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wallet_path() {
        let path = wallets_path();
        assert!(path.to_string_lossy().contains("wallets.json"));
    }
}
