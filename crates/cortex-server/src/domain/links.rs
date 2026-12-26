// Public links (docs/06 §10, Public Links): a page and everything below it, opened in a
// browser at `/s/<link>` by anyone holding the address. The server keeps only a keyed hash
// of each code, an Argon2id hash of each password and hashes of sessions and comment author
// keys; the key the codes are hashed with lives in `/data/keys/link.key`, outside
// `server.db`. A link is served through the same share-root machinery as an invitee, with
// its own projection key, bases and uploads.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hmac::{Hmac, KeyInit, Mac};
use rusqlite::Connection;
use sha2::Sha256;
use subtle::ConstantTimeEq;
use unicode_normalization::UnicodeNormalization;

use crate::db::links::{self, LinkRow};
use crate::db::{now, users};
use crate::domain::client_ip::{IpKey, TrustedProxy};
use crate::domain::directory::{Directory, DirectoryError, DirectoryResult};
use crate::domain::link_guard::LinkGuard;
use crate::domain::passwords::{PasswordError, Passwords};
use crate::domain::secrets::{hash, random_bytes, random_hex};
use crate::domain::shares::{Grant, Level, MAX_RECENT_BASES, SUSPENDED_SHARE_KEEP_SECS};

// 10 base62 characters, about 59 bits (Decided Defaults 7).
pub const CODE_LEN: usize = 10;
const BASE62: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
// Bytes at or above this are redrawn, so each symbol is equally likely (248 = 4 × 62).
const BASE62_REDRAW: u8 = 248;
const LINK_KEY_BYTES: usize = 32;
const LINK_ID_BYTES: usize = 8;
const PROJECTION_KEY_BYTES: usize = 32;
// A link session lasts 12 hours (Link Sessions).
pub const SESSION_SECS: i64 = 12 * 60 * 60;
const SESSION_BYTES: usize = 32;
// The cookie holding a link's session is this followed by the link id.
pub const SESSION_COOKIE_PREFIX: &str = "cx_l_";
// A slug is the page title trimmed to about this many characters at a hyphen.
const MAX_SLUG_CHARS: usize = 40;
const MAX_NAME_CHARS: usize = 64;
// A named link's password (Decided Defaults 10).
const MIN_NAMED_PASSWORD_CHARS: usize = 10;
// A link's served bases are kept as long as sync keeps versions (docs/02 §4).
const LINK_BASE_KEEP_SECS: i64 = 90 * 24 * 60 * 60;
// Write limits per write link (Decided Defaults 24).
pub const LINK_UPLOAD_BYTES: i64 = 500 * 1000 * 1000;
pub const LINK_PAGES_PER_DAY: i64 = 1000;
const DAY_SECS: i64 = 24 * 60 * 60;

// The secret codes are hashed with, kept in its own file.
pub struct LinkKey {
    key: Vec<u8>,
}

impl LinkKey {
    // The key at `path`, made (mode 600) the first time.
    pub fn load_or_create(path: &Path) -> io::Result<Self> {
        match fs::read(path) {
            Ok(key) if key.len() == LINK_KEY_BYTES => return Ok(Self { key }),
            Ok(_) => {
                return Err(io::Error::other(format!(
                    "{} isn't a link key; move it away to make a new one, which ends every link",
                    path.display()
                )));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let key = random_bytes(LINK_KEY_BYTES)?;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(path)?;
        file.write_all(&key)?;
        file.sync_all()?;
        Ok(Self { key })
    }

    // `code` as the server stores it: HMAC-SHA-256 with the link key, in hex.
    pub fn code_hash(&self, code: &str) -> String {
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&self.key)
            .unwrap_or_else(|_| unreachable!("HMAC takes a key of any length"));
        mac.update(code.as_bytes());
        mac.finalize()
            .into_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

// Public links as this server serves them, once the admin turns them on (docs/05 §2,
// Public Exposure).
pub struct PublicLinks {
    pub key: LinkKey,
    // CORTEX_PUBLIC_URL, without a trailing `/`: where every link points.
    pub url: String,
    pub passwords: Passwords,
    pub guard: LinkGuard,
    // The proxy in front of the public listener, which names the client's IP.
    pub proxy: TrustedProxy,
    // The web view's built files: the shell and its content-hashed assets.
    pub webview: PathBuf,
}

// What a link holder's comments and saves are signed with (docs/06 §10, Web View).
const LINK_WRITER: &str = "Guest via link";
const LINK_WRITER_SUFFIX: &str = " (guest via link)";
// Longest display name kept, in characters.
const MAX_DISPLAY_NAME_CHARS: usize = 40;

// "<name> (guest via link)" for a display name, keeping only the characters a writer name
// may hold; "Guest via link" without one.
pub fn link_writer(display_name: Option<&str>) -> String {
    let kept: String = display_name
        .unwrap_or_default()
        .chars()
        .map(
            |c| match c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '\'') {
                true => c,
                false => ' ',
            },
        )
        .collect();
    let name = kept
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_DISPLAY_NAME_CHARS)
        .collect::<String>();
    match name.trim() {
        "" => LINK_WRITER.to_owned(),
        name => format!("{name}{LINK_WRITER_SUFFIX}"),
    }
}

// Whether `writer` signs a link holder's comment.
pub fn is_link_writer(writer: &str) -> bool {
    writer == LINK_WRITER || writer.ends_with(LINK_WRITER_SUFFIX)
}

impl PublicLinks {
    // The full address of a link reached by `code`.
    pub fn address(&self, slug: &str, code: &str) -> String {
        format!("{}/s/{}", self.url, segment_for(slug, code))
    }

    // Whether `password` matches `stored`, link `link_id`'s hash. The try counts for `ip` in
    // a task of its own, so it counts even when the client leaves before the answer.
    pub async fn check_password(
        self: &Arc<Self>,
        ip: IpKey,
        link_id: &str,
        password: String,
        stored: String,
    ) -> Result<bool, PasswordError> {
        let (links, link_id) = (Arc::clone(self), link_id.to_owned());
        let check = async move {
            let right = links.passwords.verify(password, stored).await?;
            if right {
                links.guard.right_password(ip, &link_id);
            } else {
                links.guard.wrong_password(ip, &link_id);
            }
            Ok(right)
        };
        tokio::spawn(check)
            .await
            .unwrap_or_else(|error| Err(PasswordError::Failed(error.to_string())))
    }
}

// A fresh code: 10 base62 characters from the OS random source.
pub fn new_code() -> io::Result<String> {
    let mut code = String::with_capacity(CODE_LEN);
    while code.len() < CODE_LEN {
        for byte in random_bytes(CODE_LEN * 2)? {
            if byte < BASE62_REDRAW && code.len() < CODE_LEN {
                code.push(BASE62[usize::from(byte) % BASE62.len()] as char);
            }
        }
    }
    Ok(code)
}

// Whether `value` has a code's shape.
pub fn is_code(value: &str) -> bool {
    value.len() == CODE_LEN && value.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

// What a link lets its holders do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkLevel {
    Read,
    Comment,
    Write,
}

impl LinkLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Comment => "comment",
            Self::Write => "write",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "comment" => Some(Self::Comment),
            "write" => Some(Self::Write),
            _ => None,
        }
    }

    // The share level a link is served at.
    pub fn share_level(self) -> Level {
        match self {
            Self::Read => Level::View,
            Self::Comment => Level::Comment,
            Self::Write => Level::Edit,
        }
    }
}

// Who a link opens for: anyone holding it, or only people already invited to the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkScope {
    Anyone,
    Invited,
}

impl LinkScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Anyone => "anyone",
            Self::Invited => "invited",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "anyone" => Some(Self::Anyone),
            "invited" => Some(Self::Invited),
            _ => None,
        }
    }
}

// A link's slug from a page title: accents dropped, every run of anything but `a-z` and
// `0-9` one hyphen, trimmed to about 40 characters at a hyphen (Slug).
pub fn link_slug(title: &str) -> String {
    let mut slug = String::new();
    for char in title.nfkd().filter(char::is_ascii) {
        if char.is_ascii_alphanumeric() {
            slug.push(char.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.len() <= MAX_SLUG_CHARS {
        return slug.to_owned();
    }
    let cut = &slug[..MAX_SLUG_CHARS];
    match cut.rfind('-') {
        Some(at) if at > 0 => cut[..at].to_owned(),
        _ => cut.to_owned(),
    }
}

// Whether `name` can be a custom link name: `a-z`, `0-9` and inner single hyphens, never
// ending in a hyphen and 10 letters or digits, nor being 10 of them, so it is never read as
// a code (Resolving a Link).
pub fn is_valid_name(name: &str) -> bool {
    let shaped = !name.is_empty()
        && name.len() <= MAX_NAME_CHARS
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--");
    let like_code = name.len() >= CODE_LEN && is_code(&name[name.len() - CODE_LEN..]) && {
        let rest = &name[..name.len() - CODE_LEN];
        rest.is_empty() || rest.ends_with('-')
    };
    shaped && !like_code
}

// Whether `password` may guard a named link: 10 or more characters and zxcvbn 3 or more.
pub fn strong_enough(password: &str) -> bool {
    password.chars().count() >= MIN_NAMED_PASSWORD_CHARS
        && zxcvbn::zxcvbn(password, &[]).score() >= zxcvbn::Score::Three
}

// `/s/<segment>` for a link and the code it was reached by.
pub fn segment_for(slug: &str, code: &str) -> String {
    match slug.is_empty() {
        true => code.to_owned(),
        false => format!("{slug}-{code}"),
    }
}

// A link as the owner makes it; the password comes hashed, with whether it passed
// `strong_enough`.
pub struct NewLink {
    pub level: LinkLevel,
    pub slug: String,
    pub change: LinkChange,
}

// What an owner changes on a link; `None` leaves a setting as it is.
#[derive(Default)]
pub struct LinkChange {
    pub level: Option<LinkLevel>,
    pub expires_at: Option<Option<i64>>,
    pub slug: Option<String>,
    pub name: Option<Option<String>>,
    pub scope: Option<LinkScope>,
    pub show_preview: Option<bool>,
    // `(hash, strong)` to set, or `None` to remove.
    pub password: Option<Option<(String, bool)>>,
}

// A link found for a request, live: and the segment it should be reached at, when the
// request used another slug.
#[derive(Clone, Debug)]
pub struct FoundLink {
    pub link: LinkRow,
    pub redirect: Option<String>,
}

impl FoundLink {
    pub fn level(&self) -> LinkLevel {
        LinkLevel::parse(&self.link.level).unwrap_or(LinkLevel::Read)
    }

    pub fn scope(&self) -> LinkScope {
        LinkScope::parse(&self.link.scope).unwrap_or(LinkScope::Invited)
    }
}

// Applies `change` to `link`, keeping the rules a link's settings follow together.
fn apply(link: &mut LinkRow, change: &LinkChange) -> DirectoryResult<bool> {
    let mut ends_sessions = false;
    if let Some(level) = change.level {
        link.level = level.as_str().to_owned();
    }
    if let Some(expires_at) = change.expires_at {
        link.expires_at = expires_at;
    }
    if let Some(slug) = &change.slug {
        link.slug = link_slug(slug);
    }
    if let Some(scope) = change.scope {
        link.scope = scope.as_str().to_owned();
    }
    if let Some(show) = change.show_preview {
        link.show_preview = show;
    }
    if let Some(password) = &change.password {
        ends_sessions = true;
        match password {
            Some((hash, strong)) => {
                link.password_hash = Some(hash.clone());
                link.password_strong = *strong;
            }
            None => {
                link.password_hash = None;
                link.password_strong = false;
                // A guessable name never stands alone (Password).
                if link.scope == LinkScope::Anyone.as_str() && change.name.is_none() {
                    link.name = None;
                }
            }
        }
    }
    if let Some(name) = &change.name {
        if let Some(name) = name
            && !is_valid_name(name)
        {
            return Err(DirectoryError::InvalidLinkName);
        }
        link.name = name.clone();
    }
    if link.name.is_some() && link.scope == LinkScope::Anyone.as_str() {
        if link.password_hash.is_none() {
            return Err(DirectoryError::NameNeedsSecret);
        }
        if !link.password_strong {
            return Err(DirectoryError::WeakLinkPassword);
        }
    }
    // Never a preview on a password or invite-only link (Preview).
    if link.password_hash.is_some() || link.scope == LinkScope::Invited.as_str() {
        link.show_preview = false;
    }
    Ok(ends_sessions)
}

// A taken custom name, from the table's unique index.
fn name_taken(error: rusqlite::Error) -> DirectoryError {
    match &error {
        rusqlite::Error::SqliteFailure(failure, Some(message))
            if failure.code == rusqlite::ErrorCode::ConstraintViolation
                && message.contains("share_links.name") =>
        {
            DirectoryError::LinkNameTaken
        }
        _ => DirectoryError::Db(error),
    }
}

// Link `link_id` of `vault_id`.
fn owned_link(conn: &Connection, vault_id: &str, link_id: &str) -> DirectoryResult<LinkRow> {
    links::by_id(conn, link_id)?
        .filter(|link| link.vault_id == vault_id)
        .ok_or_else(|| DirectoryError::UnknownLink(link_id.to_owned()))
}

// Whether `bytes` more of uploads keep `link` within its limit.
pub fn upload_fits(link: &LinkRow, bytes: i64) -> bool {
    link.upload_bytes.saturating_add(bytes) <= LINK_UPLOAD_BYTES
}

impl Directory {
    // A new link on page `page_id` of personal vault `vault_id`, and its code, sent once.
    pub fn create_link(
        &self,
        key: &LinkKey,
        vault_id: &str,
        page_id: &str,
        new: &NewLink,
    ) -> DirectoryResult<(LinkRow, String)> {
        let code = new_code()?;
        let mut link = LinkRow {
            link_id: random_hex(LINK_ID_BYTES)?,
            page_id: page_id.to_owned(),
            vault_id: vault_id.to_owned(),
            code_hash: key.code_hash(&code),
            slug: link_slug(&new.slug),
            name: None,
            password_hash: None,
            password_strong: false,
            show_preview: false,
            scope: LinkScope::Anyone.as_str().to_owned(),
            level: new.level.as_str().to_owned(),
            expires_at: None,
            active: true,
            suspended_at: None,
            key: random_bytes(PROJECTION_KEY_BYTES)?,
            upload_bytes: 0,
            created_at: now(),
        };
        apply(&mut link, &new.change)?;
        links::insert(self.db().conn(), &link).map_err(name_taken)?;
        Ok((link, code))
    }

    // Every link made from personal vault `vault_id`.
    pub fn vault_links(&self, vault_id: &str) -> DirectoryResult<Vec<LinkRow>> {
        Ok(links::of_vault(self.db().conn(), vault_id)?)
    }

    pub fn change_link(
        &self,
        vault_id: &str,
        link_id: &str,
        change: &LinkChange,
    ) -> DirectoryResult<LinkRow> {
        self.db().in_transaction(|tx| {
            let mut link = owned_link(tx, vault_id, link_id)?;
            let ends_sessions = apply(&mut link, change)?;
            links::update(tx, &link).map_err(name_taken)?;
            if ends_sessions {
                links::delete_sessions(tx, &link.link_id)?;
            }
            Ok(link)
        })
    }

    // Replaces a link's code, ending the old one and every session.
    pub fn new_link_code(
        &self,
        key: &LinkKey,
        vault_id: &str,
        link_id: &str,
    ) -> DirectoryResult<(LinkRow, String)> {
        let code = new_code()?;
        self.db().in_transaction(|tx| {
            let mut link = owned_link(tx, vault_id, link_id)?;
            link.code_hash = key.code_hash(&code);
            links::update(tx, &link)?;
            links::delete_sessions(tx, &link.link_id)?;
            Ok((link, code))
        })
    }

    // Ends a link and its sessions at once.
    pub fn revoke_link(&self, vault_id: &str, link_id: &str) -> DirectoryResult<()> {
        let db = self.db();
        let link = owned_link(db.conn(), vault_id, link_id)?;
        links::delete(db.conn(), &link.link_id)?;
        Ok(())
    }

    // The unexpired link `segment` names: a custom name first, else `<slug>-<code>` or
    // `<code>` by its last 10 characters. An expired link's sessions end here. A suspended
    // link is found too, so resolving its page can resume it; until then it serves nothing.
    pub fn find_link(&self, key: &LinkKey, segment: &str) -> DirectoryResult<Option<FoundLink>> {
        let db = self.db();
        let conn = db.conn();
        links::delete_suspended_before(conn, now() - SUSPENDED_SHARE_KEEP_SECS)?;
        let found = match is_valid_name(segment) {
            true => links::by_name(conn, segment)?.map(|link| FoundLink {
                link,
                redirect: None,
            }),
            false => None,
        };
        let found = match found {
            Some(found) => Some(found),
            None => match code_of(segment) {
                Some((slug, code)) => {
                    let hashed = key.code_hash(code);
                    links::by_code_hash(conn, &hashed)?
                        .filter(|link| {
                            bool::from(link.code_hash.as_bytes().ct_eq(hashed.as_bytes()))
                        })
                        .map(|link| {
                            let redirect =
                                (slug != link.slug).then(|| segment_for(&link.slug, code));
                            FoundLink { link, redirect }
                        })
                }
                None => None,
            },
        };
        let Some(found) = found else {
            return Ok(None);
        };
        if found.link.expires_at.is_some_and(|at| at <= now()) {
            links::delete_sessions(conn, &found.link.link_id)?;
            return Ok(None);
        }
        Ok(Some(found))
    }

    // Link `link_id` while it is unexpired and not suspended, read afresh.
    pub fn live_link(&self, link_id: &str) -> DirectoryResult<Option<LinkRow>> {
        let link = links::by_id(self.db().conn(), link_id)?;
        Ok(link.filter(|link| link.active && link.expires_at.is_none_or(|at| at > now())))
    }

    // The grant a link is served through: its page at its level, with its own projection
    // key and uploads, and no other share raising a level.
    pub fn link_grant(&self, link: &LinkRow) -> DirectoryResult<Grant> {
        let db = self.db();
        let conn = db.conn();
        let owner = users::by_vault(conn, &link.vault_id)?
            .ok_or_else(|| DirectoryError::UnknownVault(link.vault_id.clone()))?;
        let level = LinkLevel::parse(&link.level).ok_or(DirectoryError::InvalidLinkLevel)?;
        Ok(Grant {
            page_id: link.page_id.clone(),
            vault_id: link.vault_id.clone(),
            owner,
            level: level.share_level(),
            active: link.active,
            last_path: crate::db::shares::page_path(conn, &link.vault_id, &link.page_id)?
                .map(|(path, _)| path),
            others: Vec::new(),
            key: link.key.clone(),
            uploads: links::uploads(conn, &link.link_id)?,
        })
    }

    // A new 12-hour session for `link_id`; the cookie's value, whose hash alone is kept.
    // `None` unless the link's password hash is still `verified_hash`, the one just checked.
    pub fn start_link_session(
        &self,
        link_id: &str,
        verified_hash: &str,
    ) -> DirectoryResult<Option<String>> {
        let session = random_hex(SESSION_BYTES)?;
        self.db().in_transaction(|tx| {
            let stored = links::by_id(tx, link_id)?.and_then(|link| link.password_hash);
            if stored.as_deref() != Some(verified_hash) {
                return Ok(None);
            }
            links::delete_sessions_before(tx, now())?;
            links::insert_session(tx, &hash(&session), link_id, now() + SESSION_SECS)?;
            Ok(Some(session))
        })
    }

    pub fn link_session_live(&self, link_id: &str, session: &str) -> DirectoryResult<bool> {
        Ok(links::session_live(
            self.db().conn(),
            &hash(session),
            link_id,
            now(),
        )?)
    }

    // Keeps the hash of the author key a comment made through `link_id` carries.
    pub fn keep_comment_key(
        &self,
        link_id: &str,
        comment_id: &str,
        author_key: &str,
    ) -> DirectoryResult<()> {
        Ok(links::insert_comment_key(
            self.db().conn(),
            link_id,
            comment_id,
            &hash(author_key),
        )?)
    }

    // Whether `author_key` made comment `comment_id` through `link_id`, compared in constant
    // time.
    pub fn comment_key_matches(
        &self,
        link_id: &str,
        comment_id: &str,
        author_key: &str,
    ) -> DirectoryResult<bool> {
        let presented = hash(author_key);
        let stored = links::comment_key_hashes(self.db().conn(), link_id, comment_id)?;
        Ok(stored.iter().fold(false, |found, stored| {
            found | bool::from(stored.as_bytes().ct_eq(presented.as_bytes()))
        }))
    }

    // Those of `comment_ids` that `author_key` made through `link_id`.
    pub fn own_comments(
        &self,
        link_id: &str,
        mut comment_ids: Vec<String>,
        author_key: &str,
    ) -> DirectoryResult<Vec<String>> {
        let made = links::comments_of_key(self.db().conn(), link_id, &hash(author_key))?;
        comment_ids.retain(|id| made.contains(id));
        Ok(comment_ids)
    }

    pub fn forget_comment_key(
        &self,
        link_id: &str,
        comment_id: &str,
        author_key: &str,
    ) -> DirectoryResult<()> {
        Ok(links::delete_comment_key(
            self.db().conn(),
            link_id,
            comment_id,
            &hash(author_key),
        )?)
    }

    // Counts a page created through `link_id` today; false past the daily limit.
    pub fn count_link_page(&self, link_id: &str) -> DirectoryResult<bool> {
        let day = now() / DAY_SECS;
        self.db().in_transaction(|tx| {
            if links::pages_on(tx, link_id, day)? >= LINK_PAGES_PER_DAY {
                return Ok(false);
            }
            links::add_page(tx, link_id, day)?;
            Ok(true)
        })
    }

    // Counts an upload of `bytes` through `link_id` before it is stored; false past its limit.
    pub fn reserve_link_upload(&self, link_id: &str, bytes: i64) -> DirectoryResult<bool> {
        self.db().in_transaction(|tx| {
            let link = links::by_id(tx, link_id)?
                .ok_or_else(|| DirectoryError::UnknownLink(link_id.to_owned()))?;
            if !upload_fits(&link, bytes) {
                return Ok(false);
            }
            links::add_upload_bytes(tx, link_id, bytes)?;
            Ok(true)
        })
    }

    // Gives back what `reserve_link_upload` counted for an upload that wasn't stored.
    pub fn release_link_upload(&self, link_id: &str, bytes: i64) -> DirectoryResult<()> {
        Ok(links::add_upload_bytes(self.db().conn(), link_id, -bytes)?)
    }

    // Notes the stored file `name` as uploaded through `link_id`, which shows it.
    pub fn record_link_upload(&self, link_id: &str, name: &str) -> DirectoryResult<()> {
        Ok(links::insert_upload(self.db().conn(), link_id, name, name)?)
    }

    pub fn record_link_base(
        &self,
        link_id: &str,
        projected: &str,
        raw: &str,
    ) -> DirectoryResult<()> {
        let db = self.db();
        links::delete_bases_before(db.conn(), now() - LINK_BASE_KEEP_SECS)?;
        Ok(links::record_base(db.conn(), link_id, projected, raw)?)
    }

    pub fn link_raw_base(&self, link_id: &str, projected: &str) -> DirectoryResult<Option<String>> {
        Ok(links::raw_base(self.db().conn(), link_id, projected)?)
    }

    // The owner's versions `link_id` was served of late, newest first.
    pub fn recent_link_bases(&self, link_id: &str) -> DirectoryResult<Vec<String>> {
        Ok(links::recent_bases(
            self.db().conn(),
            link_id,
            MAX_RECENT_BASES,
        )?)
    }
}

// `(slug, code)` of a `<slug>-<code>` or `<code>` segment.
fn code_of(segment: &str) -> Option<(&str, &str)> {
    let split = segment.len().checked_sub(CODE_LEN)?;
    let (rest, code) = (segment.get(..split)?, segment.get(split..)?);
    if !is_code(code) {
        return None;
    }
    match rest {
        "" => Some(("", code)),
        rest => Some((rest.strip_suffix('-')?, code)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_writer_keeps_only_a_safe_display_name() {
        assert_eq!(link_writer(None), "Guest via link");
        assert_eq!(link_writer(Some("  ")), "Guest via link");
        assert_eq!(
            link_writer(Some("Ann  O'Neil")),
            "Ann O'Neil (guest via link)"
        );
        assert_eq!(
            link_writer(Some("**x:** [y](z)\n> w")),
            "x y z w (guest via link)"
        );
        assert!(is_link_writer(&link_writer(Some("Ann"))));
        assert!(!is_link_writer("ann"));
        let long = "a".repeat(100);
        assert_eq!(link_writer(Some(&long)).chars().count(), 40 + 17);
    }

    #[test]
    fn codes_are_ten_base62_characters() {
        let code = new_code().unwrap();
        assert!(is_code(&code), "{code}");
        assert_ne!(code, new_code().unwrap());
    }

    #[test]
    fn a_code_hash_depends_on_the_key() {
        let dir = tempfile::tempdir().unwrap();
        let one = LinkKey::load_or_create(&dir.path().join("keys/link.key")).unwrap();
        let again = LinkKey::load_or_create(&dir.path().join("keys/link.key")).unwrap();
        let other = LinkKey::load_or_create(&dir.path().join("other.key")).unwrap();
        assert_eq!(one.code_hash("k7Hq2mXa9P"), again.code_hash("k7Hq2mXa9P"));
        assert_ne!(one.code_hash("k7Hq2mXa9P"), other.code_hash("k7Hq2mXa9P"));
        assert_eq!(one.code_hash("k7Hq2mXa9P").len(), 64);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.path().join("keys/link.key"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn slugs_come_from_titles() {
        assert_eq!(link_slug("Q4 Plan"), "q4-plan");
        assert_eq!(link_slug("  Café — Ünïcode!  "), "cafe-unicode");
        assert_eq!(link_slug("日本語"), "");
        let long = link_slug("The quarterly planning document for the whole team of us");
        assert!(
            long.len() <= MAX_SLUG_CHARS && !long.ends_with('-'),
            "{long}"
        );
        assert_eq!(long, "the-quarterly-planning-document-for-the");
    }

    #[test]
    fn names_never_read_as_codes() {
        assert!(is_valid_name("q4-plan"));
        assert!(!is_valid_name("Q4-plan"));
        assert!(!is_valid_name("-plan"));
        assert!(!is_valid_name("plan-"));
        assert!(!is_valid_name("q4--plan"));
        assert!(!is_valid_name("plan-abcdefghij"));
        assert!(!is_valid_name("abcdefghij"));
        assert!(is_valid_name("planabcdefghij"));
    }

    #[test]
    fn segments_split_into_slug_and_code() {
        assert_eq!(
            code_of("q4-plan-k7Hq2mXa9P"),
            Some(("q4-plan", "k7Hq2mXa9P"))
        );
        assert_eq!(code_of("k7Hq2mXa9P"), Some(("", "k7Hq2mXa9P")));
        assert_eq!(code_of("q4plank7Hq2mXa9P"), None);
        assert_eq!(code_of("short"), None);
        assert_eq!(code_of("x-k7Hq2mXa9!"), None);
    }

    #[test]
    fn named_passwords_must_be_strong() {
        assert!(!strong_enough("password12"));
        assert!(!strong_enough("short"));
        assert!(strong_enough("correct horse battery staple"));
    }
}
