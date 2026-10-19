//! The flow-trades swap core: pool decoding, quoting and route search across the Solana venues,
//! the venue executors, and the route builder that turns a quoted route into the unsigned
//! transaction, wrapped in the flow-router, that the flow-trades server's `/swap` returns.
//!
//! The core runs no server, database, metrics or ingest lane, and holds no key: it builds unsigned
//! transactions and never signs or submits them. Everything a quote or a build depends on is
//! handed in by the caller; `build` lists each input with its setter and compiled default.

pub mod build;
pub mod clock;
pub mod constants;
pub mod error;
pub mod execution;
pub mod pool;
pub mod quote;
pub mod tx_version;
