//! FasTUBE Windows app internals: background worker (network + decode) and
//! the downloads pipeline. The egui shell lives in the binary (main.rs).

pub mod downloads;
pub mod smtc;
pub mod worker;
