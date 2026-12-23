// The admin CLI, run inside the container (`docker compose exec server cortex-server ...`,
// docs/05 §2). It parses arguments, calls the directory and prints; tokens and codes are
// printed once and never logged. Passwords are asked for on the terminal without echo, or
// read from standard input with `--password-stdin`, and never printed.

use std::error::Error;
use std::io::{self, BufRead, IsTerminal, Write};
use std::sync::Arc;

use clap::{Parser, Subcommand};

use crate::app;
use crate::config::Config;
use crate::domain::accounts::{self, new_password_hash};
use crate::domain::directory::{Directory, INVITE_CODE_SECS};
use crate::domain::links::LinkKey;
use crate::domain::mail::join_link;
use crate::domain::passwords::Passwords;
use crate::domain::vault_host::create_vault;

const PASSWORD_STDIN_HELP: &str =
    "Read the password from the first line of standard input, as scripts and Docker do";

#[derive(Parser)]
#[command(name = "cortex-server", version, about = "CortexMD server")]
pub struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Create the admin user, their password and their personal vault")]
    Init {
        #[arg(long)]
        admin: String,
        #[arg(long)]
        email: String,
        #[arg(long, help = PASSWORD_STDIN_HELP)]
        password_stdin: bool,
    },
    #[command(about = "Set or reset a user's password; a reset signs out their devices and agents")]
    Password {
        user: String,
        #[arg(long, help = PASSWORD_STDIN_HELP)]
        password_stdin: bool,
    },
    #[command(about = "Add a full user with a personal vault and print their invite, valid 7 days")]
    Invite { name: String, email: String },
    #[command(about = "List or remove users")]
    Users {
        #[command(subcommand)]
        command: UsersCommand,
    },
    #[command(about = "List or revoke signed-in devices")]
    Devices {
        #[command(subcommand)]
        command: DevicesCommand,
    },
    #[command(about = "Create, list or revoke a user's agent tokens for /mcp")]
    Tokens {
        #[command(subcommand)]
        command: TokensCommand,
    },
    #[command(about = "Set a vault's off-site Git backup remote")]
    Backup {
        #[command(subcommand)]
        command: BackupCommand,
    },
    #[command(about = "List shared spaces, or restore a deleted one")]
    Spaces {
        #[command(subcommand)]
        command: SpacesCommand,
    },
    #[command(about = "Serve /api/v1 and /mcp")]
    Serve,
}

#[derive(Subcommand)]
enum SpacesCommand {
    List,
    #[command(about = "Bring back a space deleted within the last 30 days")]
    Restore {
        slug: String,
    },
}

#[derive(Subcommand)]
enum UsersCommand {
    List,
    #[command(
        about = "Remove a user with their devices, agent tokens, codes and peers; their vault folder is kept"
    )]
    Remove {
        user: String,
    },
}

#[derive(Subcommand)]
enum DevicesCommand {
    List,
    Revoke { device_id: String },
}

#[derive(Subcommand)]
enum TokensCommand {
    Create {
        user: String,
        #[arg(long, default_value = "agent", help = "A label to tell tokens apart")]
        name: String,
    },
    List {
        user: String,
    },
    Revoke {
        id: String,
    },
}

#[derive(Subcommand)]
enum BackupCommand {
    #[command(about = "Push the vault to this SSH remote after each commit")]
    Set { vault_id: String, url: String },
}

impl Cli {
    pub async fn run(self, config: Config) -> Result<(), Box<dyn Error>> {
        if let Command::Serve = self.command {
            return app::serve(config).await;
        }
        let data = config.data;
        std::fs::create_dir_all(data.root())?;
        let directory = Arc::new(Directory::open(&data.server_db())?);
        let passwords = Passwords::default();
        let mut out = io::stdout().lock();
        match self.command {
            Command::Init {
                admin,
                email,
                password_stdin,
            } => {
                let password = read_password(password_stdin)?;
                let password_hash =
                    new_password_hash(&passwords, password, &[&admin, &email]).await?;
                let user = directory.init_admin(&admin, &email, Some(&password_hash), |id| {
                    create_vault(&data, id)
                })?;
                LinkKey::load_or_create(&data.link_key())?;
                writeln!(out, "Created {} with vault {}", user.name, user.vault_id)?;
            }
            Command::Password {
                user,
                password_stdin,
            } => {
                let password = read_password(password_stdin)?;
                accounts::set_password(Arc::clone(&directory), &passwords, user.clone(), password)
                    .await?;
                writeln!(out, "Set the password for {user}")?;
            }
            Command::Invite { name, email } => {
                let login = directory
                    .add_person(&name, &email, |vault_id| create_vault(&data, vault_id))?;
                writeln!(
                    out,
                    "Invited {} as {}. Invite code (works once, within {} days): {}",
                    login.user.email,
                    login.user.name,
                    INVITE_CODE_SECS / (24 * 60 * 60),
                    login.code,
                )?;
                if let Some(server_url) = &config.server_url {
                    writeln!(out, "Link: {}", join_link(server_url, &login.code))?;
                }
            }
            Command::Users { command } => match command {
                UsersCommand::List => {
                    let with_password = directory.users_with_password()?;
                    for user in directory.users()? {
                        let kind = if user.admin {
                            "admin"
                        } else if user.guest {
                            "guest"
                        } else {
                            "user"
                        };
                        let password = if with_password.contains(&user.id) {
                            "password set"
                        } else {
                            "no password"
                        };
                        writeln!(
                            out,
                            "{}\t{}\t{}\t{kind}\t{password}",
                            user.name, user.display_name, user.email,
                        )?;
                    }
                }
                UsersCommand::Remove { user } => {
                    let removed = directory.remove_user(&user)?;
                    let kept = removed.vault().map_or_else(String::new, |vault_id| {
                        format!("; their vault folder vaults/{vault_id} is kept")
                    });
                    writeln!(out, "Removed {}{kept}", removed.name)?;
                }
            },
            Command::Devices { command } => match command {
                DevicesCommand::List => {
                    for device in directory.devices()? {
                        let state = if device.revoked { "revoked" } else { "active" };
                        let seen = device
                            .last_seen_at
                            .map_or_else(|| "never".to_owned(), |at| at.to_string());
                        writeln!(
                            out,
                            "{}\t{}\t{}\t{state}\tlast seen {seen}",
                            device.device_id, device.user, device.name,
                        )?;
                    }
                }
                DevicesCommand::Revoke { device_id } => {
                    directory.revoke_device(&device_id)?;
                    writeln!(out, "Revoked {device_id}")?;
                }
            },
            Command::Tokens { command } => match command {
                TokensCommand::Create { user, name } => {
                    let token = directory.create_agent_token(&user, &name)?;
                    writeln!(
                        out,
                        "Agent token {} for {user} (shown once):\n{}",
                        token.id, token.token,
                    )?;
                }
                TokensCommand::List { user } => {
                    for token in directory.agent_tokens(&user)? {
                        let state = if token.revoked { "revoked" } else { "active" };
                        let used = token
                            .last_used_at
                            .map_or_else(|| "never".to_owned(), |at| at.to_string());
                        writeln!(
                            out,
                            "{}\t{}\t{state}\tlast used {used}",
                            token.id, token.name
                        )?;
                    }
                }
                TokensCommand::Revoke { id } => {
                    directory.revoke_agent_token(&id)?;
                    writeln!(out, "Revoked agent token {id}")?;
                }
            },
            Command::Backup {
                command: BackupCommand::Set { vault_id, url },
            } => {
                directory.set_backup_remote(&vault_id, &url)?;
                writeln!(
                    out,
                    "Vault {vault_id} will push to its backup remote after each commit"
                )?;
            }
            Command::Spaces { command } => match command {
                SpacesCommand::List => {
                    for summary in directory.space_summaries()? {
                        let space = &summary.space;
                        let state = match (space.deleted_at, space.archived) {
                            (Some(at), _) => format!("deleted {at}"),
                            (None, true) => "archived".to_owned(),
                            (None, false) => "active".to_owned(),
                        };
                        writeln!(
                            out,
                            "{}\t{}\t{}\towner {}\t{} members\t{state}",
                            space.slug,
                            space.vault_id,
                            space.name,
                            summary.owner.as_deref().unwrap_or("-"),
                            summary.members,
                        )?;
                    }
                }
                SpacesCommand::Restore { slug } => {
                    let space = directory.restore_space(&slug)?;
                    writeln!(out, "Restored {} ({})", space.name, space.vault_id)?;
                }
            },
            Command::Serve => unreachable!("served above"),
        }
        Ok(())
    }
}

// The password from standard input's first line, or asked for twice on the terminal.
fn read_password(from_stdin: bool) -> Result<String, Box<dyn Error>> {
    if from_stdin {
        return Ok(first_line(io::stdin().lock())?);
    }
    if !io::stdin().is_terminal() {
        return Err(
            "no terminal to ask for the password on; pipe it in with --password-stdin".into(),
        );
    }
    let password = rpassword::prompt_password("Password: ")?;
    if rpassword::prompt_password("Repeat the password: ")? != password {
        return Err("the two passwords differ; nothing was changed".into());
    }
    Ok(password)
}

// The first line of `input` without its line ending; an empty one is refused.
fn first_line(mut input: impl BufRead) -> io::Result<String> {
    let mut line = String::new();
    input.read_line(&mut line)?;
    let password = line.trim_end_matches(['\r', '\n']);
    if password.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "standard input held no password",
        ));
    }
    Ok(password.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piped_password_is_its_first_line_as_typed() {
        let read = |text: &str| first_line(text.as_bytes()).ok();
        assert_eq!(read("violet kettle\n"), Some("violet kettle".to_owned()));
        assert_eq!(
            read("  spaced  \r\nsecond\n"),
            Some("  spaced  ".to_owned())
        );
        assert_eq!(read("no newline"), Some("no newline".to_owned()));
        assert_eq!(read(""), None);
        assert_eq!(read("\n"), None);
    }

    #[test]
    fn init_takes_a_piped_password_and_password_names_its_user() {
        let cli = Cli::try_parse_from([
            "cortex-server",
            "init",
            "--admin",
            "alice",
            "--email",
            "alice@example.com",
            "--password-stdin",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Command::Init {
                password_stdin: true,
                ..
            }
        ));
        let cli = Cli::try_parse_from(["cortex-server", "password", "bob"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Password { ref user, password_stdin: false } if user == "bob"
        ));
        assert!(Cli::try_parse_from(["cortex-server", "pair", "bob"]).is_err());
    }
}
