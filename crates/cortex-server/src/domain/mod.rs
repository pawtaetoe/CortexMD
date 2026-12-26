// Server rules and orchestration, free of HTTP: accounts and tokens, hosted vaults, events,
// Git history and the auto-commit worker, and the admin's GitHub mirror.

pub mod accounts;
pub mod agent_host;
mod agent_tokens;
mod backup_remotes;
pub mod client_ip;
mod devices;
pub mod directory;
pub mod events;
pub mod git;
pub mod git_worker;
pub mod github;
pub mod github_worker;
pub mod history;
pub mod link_guard;
pub mod links;
pub mod mail;
pub mod mirror_thread;
pub mod names;
pub mod passwords;
pub mod peers;
pub mod presence;
pub mod rate_limit;
pub mod secrets;
pub mod shares;
pub mod sign_in;
pub mod spaces;
pub mod staging;
pub mod vault_host;
pub mod watcher;
