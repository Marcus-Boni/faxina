//! Motor do Faxina: o que pode ser limpo, simulação, limpeza e relatório. Sem interface.
#![cfg(windows)]
mod account;
mod ai;
mod apps;
mod catalog;
pub mod checkup;
mod clean;
mod docker;
pub mod engine;
mod entry;
mod env;
mod guard;
mod measure;
pub mod model;
mod packages;
mod pieces;
mod projects;
mod roots;
#[cfg(test)]
mod tests;
mod tools;
mod unused;
pub use account::sid;
pub use engine::{analyze, analyze_projects, clean, simulate, volumes};
pub use faxina_disk as disk;
pub use measure::space;
pub use model::*;
pub use roots::default_project_roots;
