//! Motor do Faxina: o que pode ser limpo, simulação, limpeza e relatório. Sem interface.
#![cfg(windows)]
pub mod engine;
pub mod model;
pub use engine::{analyze, clean, simulate, volumes};
pub use faxina_disk as disk;
pub use model::*;
