#![allow(dead_code)]

//! Minara — a tiny production-ready blockchain.
//!
//! The crate is built with one of two feature sets:
//!
//! * `native` (default): the full node with SQLite (rusqlite) persistence,
//!   TCP P2P networking, JSON-RPC, embedded web wallet and explorer servers.
//! * `wasm`: a browser-node core compiled to `wasm32-unknown-unknown`. SQLite
//!   persistence is provided by [sqlite-wasm] through a small JS bridge and
//!   networking by WebRTC data channels (see [`wasm`]).

// Platform-independent core.
pub mod blockchain;
pub mod contracts;
pub mod crypto;
pub mod proto;
pub mod rpc_core;
pub mod state;
pub mod vm;

// Native-only subsystems (std::net / std::fs / threads / rusqlite).
#[cfg(feature = "native")]
pub mod consensus;
#[cfg(feature = "native")]
pub mod explorer;
#[cfg(feature = "native")]
pub mod network;
#[cfg(feature = "native")]
pub mod rpc;
#[cfg(feature = "native")]
pub mod wallet;
#[cfg(feature = "native")]
pub mod web;

// Browser-node driver + sqlite-wasm/WebRTC backends (wasm32 only).
#[cfg(feature = "wasm")]
pub mod wasm;
