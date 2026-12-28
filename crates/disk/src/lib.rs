//! Camada de disco do Faxina: varrer, medir, apagar com segurança e achar quem trava.
#![cfg(windows)]
pub mod checkup;
pub mod elevate;
pub mod lock;
pub mod memory;
pub mod mft;
pub mod nt;
pub mod remove;
pub mod startup;
pub mod tree;
pub mod walk;
mod wire;
