// CortexMD's server (docs/02): a thin transport over `vault-core`, which does every vault
// read and write. Layers: `http` and `cli` (transport), `domain` (rules and workers), `db`
// (`server.db`).

pub mod app;
pub mod cli;
pub mod config;
pub mod db;
pub mod domain;
pub mod http;
