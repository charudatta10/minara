#![allow(dead_code)]

mod blockchain;
mod consensus;
mod contracts;
mod crypto;
mod explorer;
mod network;
mod rpc;
mod state;
mod vm;
mod wallet;

use std::env;
use std::process;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        process::exit(1);
    }
    match args[1].as_str() {
        "init" => cli_init(),
        "node" => cli_node(&args),
        "status" => cli_status(),
        "wallet" => cli_wallet(&args),
        "send" => cli_send(&args),
        "block" => cli_block(&args),
        "tx" => cli_tx(&args),
        "contract" => cli_contract(&args),
        "peers" => cli_peers(),
        _ => {
            eprintln!("Unknown command: {}", args[1]);
            print_usage();
            process::exit(1);
        }
    }
}

fn print_usage() {
    eprintln!("Usage: microchain <command>");
    eprintln!("Commands:");
    eprintln!("  init                              Initialize a new blockchain");
    eprintln!("  node [--validator] [--peer ADDR]  Start the node");
    eprintln!("  status                            Show chain status");
    eprintln!("  wallet new                        Create a new wallet");
    eprintln!("  wallet list                       List all wallets");
    eprintln!("  wallet balance <address>          Show wallet balance");
    eprintln!("  send <to> <amount>                Send tokens");
    eprintln!("  block [height]                    Show block details");
    eprintln!("  tx <hash>                         Show transaction details");
    eprintln!("  contract assemble <file.asm>      Assemble contract");
    eprintln!("  contract disassemble <file.bin>   Disassemble contract");
    eprintln!("  contract deploy <file.bin>        Deploy contract");
    eprintln!("  contract call <addr> <method> [args]  Call contract");
    eprintln!("  peers                             List connected peers");
}

fn cli_init() {
    if let Err(e) = blockchain::chain::init_genesis() {
        eprintln!("Error: {}", e);
        process::exit(1);
    }
    println!("Blockchain initialized.");
}

fn cli_node(args: &[String]) {
    let is_validator = args.iter().any(|a| a == "--validator");
    let peer: Option<String> = args.windows(2).find_map(|w| {
        if w[0] == "--peer" {
            Some(w[1].clone())
        } else {
            None
        }
    });
    if let Err(e) = network::start_node(is_validator, peer.as_deref()) {
        eprintln!("Error: {}", e);
        process::exit(1);
    }
}

fn cli_status() {
    if let Err(e) = rpc::print_status() {
        eprintln!("Error: {}", e);
        process::exit(1);
    }
}

fn cli_wallet(args: &[String]) {
    if args.len() < 3 {
        eprintln!("Usage: microchain wallet <new|list|balance> [address]");
        process::exit(1);
    }
    match args[2].as_str() {
        "new" => {
            if let Err(e) = wallet::create_wallet() {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        }
        "list" => {
            if let Err(e) = wallet::list_wallets() {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        }
        "balance" => {
            if args.len() < 4 {
                eprintln!("Usage: microchain wallet balance <address>");
                process::exit(1);
            }
            if let Err(e) = wallet::show_balance(&args[3]) {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        }
        _ => {
            eprintln!("Unknown wallet command: {}", args[2]);
            process::exit(1);
        }
    }
}

fn cli_send(args: &[String]) {
    if args.len() < 4 {
        eprintln!("Usage: microchain send <to> <amount>");
        process::exit(1);
    }
    let amount: u64 = args[3].parse().unwrap_or_else(|_| {
        eprintln!("Invalid amount");
        process::exit(1);
    });
    if let Err(e) = wallet::send(&args[2], amount) {
        eprintln!("Error: {}", e);
        process::exit(1);
    }
}

fn cli_block(args: &[String]) {
    if args.len() < 3 {
        eprintln!("Usage: microchain block <height>");
        process::exit(1);
    }
    let height: u64 = args[2].parse().unwrap_or_else(|_| {
        eprintln!("Invalid height");
        process::exit(1);
    });
    if let Err(e) = blockchain::chain::show_block(height) {
        eprintln!("Error: {}", e);
        process::exit(1);
    }
}

fn cli_tx(args: &[String]) {
    if args.len() < 3 {
        eprintln!("Usage: microchain tx <hash>");
        process::exit(1);
    }
    if let Err(e) = blockchain::chain::show_tx(&args[2]) {
        eprintln!("Error: {}", e);
        process::exit(1);
    }
}

fn cli_contract(args: &[String]) {
    if args.len() < 3 {
        eprintln!("Usage: microchain contract <assemble|disassemble|deploy|call>");
        process::exit(1);
    }
    match args[2].as_str() {
        "assemble" => {
            if args.len() < 4 {
                eprintln!("Usage: microchain contract assemble <file.asm>");
                process::exit(1);
            }
            if let Err(e) = contracts::assemble(&args[3]) {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        }
        "disassemble" => {
            if args.len() < 4 {
                eprintln!("Usage: microchain contract disassemble <file.bin>");
                process::exit(1);
            }
            if let Err(e) = contracts::disassemble(&args[3]) {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        }
        "deploy" => {
            if args.len() < 4 {
                eprintln!("Usage: microchain contract deploy <file.bin>");
                process::exit(1);
            }
            if let Err(e) = contracts::deploy(&args[3]) {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        }
        "call" => {
            if args.len() < 5 {
                eprintln!("Usage: microchain contract call <address> <method> [args...]");
                process::exit(1);
            }
            let extra_args: Vec<String> = args[5..].to_vec();
            if let Err(e) = contracts::call(&args[3], &args[4], &extra_args) {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        }
        _ => {
            eprintln!("Unknown contract command: {}", args[2]);
            process::exit(1);
        }
    }
}

fn cli_peers() {
    if let Err(e) = network::list_peers() {
        eprintln!("Error: {}", e);
        process::exit(1);
    }
}
