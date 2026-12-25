use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use rusqlite::{
    Connection, OptionalExtension, Row, ToSql, Transaction, TransactionBehavior, params,
    params_from_iter,
};

use crate::error::Result;
use crate::index::extract::NoteFacts;
use crate::notes::calendar::{DatedTask, EventDates};
use crate::notes::gh_ref::{IssueRef, RepoName};
use crate::notes::path::VaultPath;
use crate::notes::policy::{WritePolicy, is_template};
use crate::notes::tasks::{Priority, Task};
use crate::store::hash::RevHash;

// Bump on any schema change: the index is rebuilt, never migrated (docs/05 §3).
// 12: page embeds (`![[page]]`) became links, not attachments.
// 13: more text next to backticks and in lists reads as links.
const SCHEMA_VERSION: i64 = 13;
// - `properties`: the frontmatter as a JSON object (`NoteFacts::properties`).
// - `tasks.tags`: a task's lowercased tags joined by spaces, for its tag filter.
const SCHEMA: &str = "
    CREATE TABLE notes (
        id INTEGER PRIMARY KEY,
        path TEXT NOT NULL UNIQUE,
        title TEXT NOT NULL,
        icon TEXT,
        type TEXT,
        status TEXT,
        author TEXT,
        write_policy TEXT NOT NULL,
        open_reviews INTEGER NOT NULL,
        template INTEGER NOT NULL,
        rev_hash TEXT NOT NULL,
        mtime INTEGER NOT NULL,
        size INTEGER NOT NULL,
        properties TEXT NOT NULL,
        page_id TEXT
    );
    CREATE INDEX notes_by_page_id ON notes (page_id) WHERE page_id IS NOT NULL;
    CREATE VIRTUAL TABLE notes_fts USING fts5(title, tags, body, tokenize = 'porter unicode61');
    CREATE VIRTUAL TABLE notes_cjk USING fts5(title, body, tokenize = 'trigram');
    CREATE TABLE observations (note_id INTEGER NOT NULL, tag TEXT NOT NULL, content TEXT NOT NULL);
    CREATE INDEX observations_by_note ON observations (note_id);
    CREATE INDEX observations_by_tag ON observations (tag);
    CREATE TABLE links (note_id INTEGER NOT NULL, dst_slug TEXT NOT NULL COLLATE NOCASE);
    CREATE INDEX links_by_note ON links (note_id);
    CREATE INDEX links_by_dst ON links (dst_slug);
    CREATE TABLE gh_refs (
        note_id INTEGER NOT NULL,
        repo TEXT NOT NULL COLLATE NOCASE,
        number TEXT NOT NULL
    );
    CREATE INDEX gh_refs_by_note ON gh_refs (note_id);
    CREATE INDEX gh_refs_by_issue ON gh_refs (repo, number);
    CREATE TABLE space_links (note_id INTEGER NOT NULL, space TEXT NOT NULL, path TEXT NOT NULL);
    CREATE INDEX space_links_by_note ON space_links (note_id);
    CREATE INDEX space_links_by_space ON space_links (space);
    CREATE TABLE embeds (note_id INTEGER NOT NULL, attachment_path TEXT NOT NULL, alias TEXT);
    CREATE INDEX embeds_by_note ON embeds (note_id);
    CREATE INDEX embeds_by_attachment ON embeds (attachment_path);
    CREATE TABLE events (
        note_id INTEGER PRIMARY KEY,
        date TEXT NOT NULL,
        end_date TEXT NOT NULL,
        time TEXT,
        end_time TEXT
    );
    CREATE INDEX events_by_date ON events (date);
    CREATE TABLE tasks (
        note_id INTEGER NOT NULL,
        line INTEGER NOT NULL,
        text TEXT NOT NULL,
        due TEXT,
        scheduled TEXT,
        start TEXT,
        priority TEXT,
        tags TEXT NOT NULL,
        done INTEGER NOT NULL
    );
    CREATE INDEX tasks_by_note ON tasks (note_id);
    CREATE INDEX tasks_by_due ON tasks (due);
    CREATE INDEX tasks_open_by_due ON tasks (due) WHERE done = 0;
";
// What every search query selects, before its snippet, and the filter it applies. Templates
// are never hits (docs/01 §1).
const HIT_COLUMNS: &str =
    "n.path, n.title, n.type, n.status, n.write_policy, n.open_reviews, n.rev_hash";
const HIT_FILTER: &str = "(?3 IS NULL OR n.type = ?3) AND (?4 IS NULL OR n.status = ?4)
    AND (?5 IS NULL OR n.path LIKE ?5 ESCAPE '\\') AND NOT n.template";
// Most events, and most tasks, one calendar range returns.
const CALENDAR_LIMIT: i64 = 1000;
// Body characters a gallery card's text is cut from; far more than one card shows.
const PREVIEW_BODY_CHARS: i64 = 1500;
// Trigram matching needs at least three characters.
const MIN_TRIGRAM_CHARS: usize = 3;
// A literal match's snippet: characters kept before the first term, and in all.
const LITERAL_SNIPPET_LEAD: i64 = 40;
const LITERAL_SNIPPET_CHARS: i64 = 100;
// Words in a ranked match's snippet.
const SNIPPET_WORDS: usize = 12;
// Characters such a snippet has at most, however long its words are.
const MAX_SNIPPET_CHARS: usize = 300;
// SQLite's snippets go through a page once for each match in it. The most words one search has it
// go through; a page past that shows its words from the first match on.
const SNIPPET_EFFORT: usize = 40_000_000;
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

// When a file was last indexed, to skip unchanged files on scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileStamp {
    pub rev_hash: RevHash,
    pub mtime: i64,
    pub size: i64,
}

// A note as lists show it: its title and page icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteListing {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
}

// A note as a folder's Table and Kanban views show it (docs/03 §4 item 3), with its hash
// for property edits and its frontmatter as a JSON object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderNote {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub rev_hash: RevHash,
    pub properties: String,
}

// A gallery card's makings: the start of a note's body and the first picture it embeds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotePreview {
    pub body: String,
    pub image: Option<String>,
}

// A note linking to another, with its body as last indexed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkingNote {
    pub path: String,
    pub title: String,
    pub body: String,
}

// An event page as the calendar shows it (docs/01 §7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarEvent {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub dates: EventDates,
}

// A calendar page (`calendar: true`) with its frontmatter `color`, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarPage {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub color: Option<String>,
}

// A dated task with its page, and the page's hash for ticking it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarTask {
    pub path: String,
    pub title: String,
    pub rev_hash: RevHash,
    pub task: DatedTask,
}

// A task line with its page, and the page's hash for ticking it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedTask {
    pub path: String,
    pub title: String,
    pub icon: Option<String>,
    pub rev_hash: RevHash,
    pub task: Task,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskStatus {
    Open,
    Done,
    Any,
}

// Which due days a task list keeps: any, none (undated tasks), or a range of `YYYY-MM-DD`
// days, inclusive, either end open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DueFilter<'a> {
    Any,
    None,
    Within {
        from: Option<&'a str>,
        to: Option<&'a str>,
    },
}

// What a task list keeps: `page` a note path, `tag` without its `#`, any case.
#[derive(Clone, Copy, Debug)]
pub struct TaskQuery<'a> {
    pub status: TaskStatus,
    pub due: DueFilter<'a>,
    pub page: Option<&'a str>,
    pub tag: Option<&'a str>,
    pub limit: usize,
}

// A search match with what an agent needs to decide whether, and how, to edit it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub path: String,
    pub title: String,
    pub snippet: String,
    // `attachment` for an attachment's extracted text.
    pub note_type: Option<String>,
    pub status: Option<String>,
    pub write_policy: WritePolicy,
    pub open_reviews: usize,
    pub rev_hash: RevHash,
}

// Frontmatter values a search keeps to, and the path prefix it keeps under; `None` matches
// any.
#[derive(Clone, Copy, Debug, Default)]
pub struct SearchFilter<'a> {
    pub note_type: Option<&'a str>,
    pub status: Option<&'a str>,
    pub under: Option<&'a str>,
}

// Disposable search and link index in `.cortex/index.db` (docs/02 §2).
pub struct IndexDb {
    conn: Connection,
}

impl IndexDb {
    pub fn open(file: &Path) -> Result<Self> {
        let conn = Connection::open(file)?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let conn = match version {
            SCHEMA_VERSION => conn,
            _ => {
                drop(conn);
                recreate(file)?
            }
        };
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0))?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        // The attachment worker writes through a second connection.
        conn.busy_timeout(BUSY_TIMEOUT)?;
        Ok(Self { conn })
    }

    pub fn upsert(&mut self, path: &VaultPath, facts: &NoteFacts, stamp: &FileStamp) -> Result<()> {
        let tx = self.write_transaction()?;
        if let Some(id) = note_id(&tx, path.as_str())? {
            delete_rows(&tx, id)?;
        }
        tx.execute(
            "INSERT INTO notes (path, title, icon, type, status, author, write_policy, open_reviews, template, rev_hash, mtime, size, properties, page_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                path.as_str(),
                facts.title,
                facts.icon,
                facts.note_type,
                facts.status,
                facts.author,
                facts.write_policy.as_str(),
                facts.open_reviews as i64,
                is_template(path),
                stamp.rev_hash.as_str(),
                stamp.mtime,
                stamp.size,
                facts.properties,
                facts.page_id,
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO notes_fts (rowid, title, tags, body) VALUES (?1, ?2, ?3, ?4)",
            params![id, facts.title, facts.tags.join(" "), facts.body],
        )?;
        tx.execute(
            "INSERT INTO notes_cjk (rowid, title, body) VALUES (?1, ?2, ?3)",
            params![id, facts.title, facts.body],
        )?;
        for link in &facts.links {
            tx.execute(
                "INSERT INTO links (note_id, dst_slug) VALUES (?1, ?2)",
                params![id, link],
            )?;
        }
        for issue in &facts.gh_refs {
            tx.execute(
                "INSERT INTO gh_refs (note_id, repo, number) VALUES (?1, ?2, ?3)",
                params![id, issue.repo.as_str(), issue.number.to_string()],
            )?;
        }
        for link in &facts.space_links {
            tx.execute(
                "INSERT INTO space_links (note_id, space, path) VALUES (?1, ?2, ?3)",
                params![id, link.space, link.path],
            )?;
        }
        for embed in &facts.embeds {
            tx.execute(
                "INSERT INTO embeds (note_id, attachment_path, alias) VALUES (?1, ?2, ?3)",
                params![id, embed.path, embed.alias],
            )?;
        }
        for observation in &facts.observations {
            tx.execute(
                "INSERT INTO observations (note_id, tag, content) VALUES (?1, ?2, ?3)",
                params![id, observation.tag, observation.content],
            )?;
        }
        if let Some(event) = &facts.event {
            tx.execute(
                "INSERT INTO events (note_id, date, end_date, time, end_time)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, event.date, event.end, event.time, event.end_time],
            )?;
        }
        for task in &facts.tasks {
            tx.execute(
                "INSERT INTO tasks (note_id, line, text, due, scheduled, start, priority, tags, done)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    id,
                    task.line as i64,
                    task.text,
                    task.due,
                    task.scheduled,
                    task.start,
                    task.priority.map(Priority::as_str),
                    task.tags.join(" "),
                    task.done,
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn remove(&mut self, path: &str) -> Result<()> {
        let tx = self.write_transaction()?;
        if let Some(id) = note_id(&tx, path)? {
            delete_rows(&tx, id)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn stamps(&self) -> Result<HashMap<String, FileStamp>> {
        let mut statement = self
            .conn
            .prepare("SELECT path, rev_hash, mtime, size FROM notes")?;
        let rows = statement.query_map([], |row| {
            let stamp = FileStamp {
                rev_hash: RevHash::from_stored(row.get(1)?),
                mtime: row.get(2)?,
                size: row.get(3)?,
            };
            Ok((row.get(0)?, stamp))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        self.search_filtered(query, &SearchFilter::default(), limit)
    }

    // Ranked full-text search; CJK queries use the trigram table (docs/02 §2).
    pub fn search_filtered(
        &self,
        query: &str,
        filter: &SearchFilter,
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        // SQLite ends a query string at a NUL, so control characters only separate words.
        let query: String = query
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let query = query.as_str();
        let limit = limit as i64;
        let (note_type, status) = (filter.note_type, filter.status);
        let under = filter
            .under
            .map(|prefix| format!("{}%", escape_like(prefix)));
        // The word index drops punctuation and most emoji, so such a query matches literally.
        if !query.trim().is_empty() && !query.chars().any(char::is_alphanumeric) {
            let terms: Vec<&str> = query.split_whitespace().collect();
            let each_found: String = (6..6 + terms.len())
                .map(|index| {
                    format!(" AND (instr(n.title, ?{index}) > 0 OR instr(c.body, ?{index}) > 0)")
                })
                .collect();
            let mut values: Vec<&dyn ToSql> = vec![&"", &limit, &note_type, &status, &under];
            values.extend(terms.iter().map(|term| term as &dyn ToSql));
            return self.hits(
                &format!(
                    "SELECT {HIT_COLUMNS},
                     substr(c.body, max(instr(c.body, ?6) - {LITERAL_SNIPPET_LEAD}, 1), {LITERAL_SNIPPET_CHARS})
                     FROM notes_cjk c JOIN notes n ON n.id = c.rowid
                     WHERE {HIT_FILTER}{each_found}
                     ORDER BY instr(n.title, ?6) = 0, n.title LIMIT ?2"
                ),
                params_from_iter(values),
            );
        }
        if !query.chars().any(is_cjk) {
            let Some(fts) = fts_query(query) else {
                return Ok(Vec::new());
            };
            let hits = self.hits(
                &format!(
                    "SELECT {HIT_COLUMNS}, '' FROM notes_fts JOIN notes n ON n.id = notes_fts.rowid
                     WHERE notes_fts MATCH ?1 AND {HIT_FILTER}
                     ORDER BY bm25(notes_fts, 10.0, 5.0, 1.0) LIMIT ?2"
                ),
                params![fts, limit, note_type, status, under],
            )?;
            return self.with_snippets(
                hits,
                "notes_fts",
                &fts,
                &query.split_whitespace().collect::<Vec<_>>(),
            );
        }
        // Each word must appear, not the whole query as one run:
        // - Words of 3+ chars match as trigram phrases in title or body.
        // - Shorter words, too short for trigrams, must be in the title.
        let (phrases, short): (Vec<&str>, Vec<&str>) = query
            .split_whitespace()
            .partition(|word| word.chars().count() >= MIN_TRIGRAM_CHARS);
        let matched = phrases
            .iter()
            .map(|phrase| quote_phrase(phrase))
            .collect::<Vec<_>>()
            .join(" ");
        let short: Vec<String> = short.into_iter().map(escape_like).collect();
        let in_title: String = (6..6 + short.len())
            .map(|index| format!(" AND n.title LIKE '%' || ?{index} || '%' ESCAPE '\\'"))
            .collect();
        let mut values: Vec<&dyn ToSql> = vec![&matched, &limit, &note_type, &status, &under];
        values.extend(short.iter().map(|word| word as &dyn ToSql));
        if matched.is_empty() {
            return self.hits(
                &format!(
                    "SELECT {HIT_COLUMNS}, '' FROM notes n
                     WHERE {HIT_FILTER}{in_title} ORDER BY n.title LIMIT ?2"
                ),
                params_from_iter(values),
            );
        }
        let hits = self.hits(
            &format!(
                "SELECT {HIT_COLUMNS}, '' FROM notes_cjk JOIN notes n ON n.id = notes_cjk.rowid
                 WHERE notes_cjk MATCH ?1 AND {HIT_FILTER}{in_title} ORDER BY rank LIMIT ?2"
            ),
            params_from_iter(values),
        )?;
        self.with_snippets(hits, "notes_cjk", &matched, &phrases)
    }

    // `hits` with the words of each page's body around what `matched`, made of `terms`, finds in
    // `table`.
    fn with_snippets(
        &self,
        mut hits: Vec<SearchHit>,
        table: &str,
        matched: &str,
        terms: &[&str],
    ) -> Result<Vec<SearchHit>> {
        let by_letter = table == "notes_cjk";
        let column = if by_letter { 1 } else { 2 };
        let mut body = self.conn.prepare(&format!(
            "SELECT f.rowid, f.body FROM notes n JOIN {table} f ON f.rowid = n.id WHERE n.path = ?1"
        ))?;
        let matches = Matches::of(terms, by_letter);
        let mut left = SNIPPET_EFFORT;
        let mut by_id = HashMap::new();
        for (index, hit) in hits.iter_mut().enumerate() {
            let (id, text): (i64, String) =
                body.query_row([&hit.path], |row| Ok((row.get(0)?, row.get(1)?)))?;
            let cost = matches.snippet_cost(&text);
            if cost <= left {
                left -= cost;
                by_id.insert(id, index);
            } else {
                hit.snippet = matches.first_snippet(&text);
            }
        }
        // The `+` has the search run once for all pages, not once for each.
        let ids: Vec<String> = by_id.keys().map(i64::to_string).collect();
        let mut snippets = self.conn.prepare(&format!(
            "SELECT rowid, snippet({table}, {column}, '', '', '…', {SNIPPET_WORDS}) FROM {table}
             WHERE {table} MATCH ?1 AND +rowid IN ({})",
            ids.join(","),
        ))?;
        let mut rows = snippets.query([matched])?;
        while let Some(row) = rows.next()? {
            hits[by_id[&row.get(0)?]].snippet = row.get(1)?;
        }
        for hit in &mut hits {
            if let Some((end, _)) = hit.snippet.char_indices().nth(MAX_SNIPPET_CHARS) {
                hit.snippet.truncate(end);
                hit.snippet.push('…');
            }
        }
        Ok(hits)
    }

    // Notes linking to `path` via `[[folder/slug]]`, case-insensitively.
    pub fn backlinks(&self, path: &VaultPath) -> Result<Vec<String>> {
        let slug = path.as_str().strip_suffix(".md").unwrap_or(path.as_str());
        let mut statement = self.conn.prepare(
            "SELECT DISTINCT n.path FROM links l JOIN notes n ON n.id = l.note_id
             WHERE l.dst_slug = ?1 ORDER BY n.path",
        )?;
        let rows = statement.query_map([slug], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Notes linking to `slug` or to anything under it, ASCII case-insensitively.
    pub fn backlinks_under(&self, slug: &str) -> Result<Vec<String>> {
        let mut statement = self.conn.prepare(
            "SELECT DISTINCT n.path FROM links l JOIN notes n ON n.id = l.note_id
             WHERE l.dst_slug = ?1 OR l.dst_slug LIKE ?2 ESCAPE '\\' ORDER BY n.path",
        )?;
        let under = format!("{}/%", escape_like(slug));
        let rows = statement.query_map(params![slug, under], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // As `backlinks` without templates, with each note's title and indexed body, so no file is
    // read. `backlinks` keeps templates, as moves rewrite links in them too.
    pub fn linking_notes(&self, path: &VaultPath) -> Result<Vec<LinkingNote>> {
        let slug = path.as_str().strip_suffix(".md").unwrap_or(path.as_str());
        let mut statement = self.conn.prepare(
            "SELECT n.path, n.title, f.body FROM notes n JOIN notes_fts f ON f.rowid = n.id
             WHERE n.id IN (SELECT note_id FROM links WHERE dst_slug = ?1) AND NOT n.template
             ORDER BY n.path",
        )?;
        let rows = statement.query_map([slug], |row| {
            Ok(LinkingNote {
                path: row.get(0)?,
                title: row.get(1)?,
                body: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Notes whose indexed body may name `name`, for unlinked mentions: a phrase match of its
    // words (stemmed, so more than whole words), or of its text for CJK, which needs at least
    // three characters. By title, `limit` from `offset`, with templates, attachments and
    // `exclude` left out; each with its body and hash.
    pub fn mention_candidates(
        &self,
        name: &str,
        exclude: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<(LinkingNote, RevHash)>> {
        let (table, phrase) = if name.chars().any(is_cjk) {
            if name.chars().count() < MIN_TRIGRAM_CHARS {
                return Ok(Vec::new());
            }
            ("notes_cjk", quote_phrase(name))
        } else {
            let words: Vec<&str> = name
                .split(|c: char| !c.is_alphanumeric())
                .filter(|word| !word.is_empty())
                .collect();
            if words.is_empty() {
                return Ok(Vec::new());
            }
            ("notes_fts", quote_phrase(&words.join(" ")))
        };
        let mut statement = self.conn.prepare(&format!(
            "SELECT n.path, n.title, f.body, n.rev_hash FROM {table} f JOIN notes n ON n.id = f.rowid
             WHERE {table} MATCH ?1 AND NOT n.template AND n.type IS NOT 'attachment'
               AND n.path <> ?2
             ORDER BY n.title COLLATE NOCASE, n.path LIMIT ?3 OFFSET ?4"
        ))?;
        let query = format!("body : {phrase}");
        let rows = statement.query_map(
            params![query, exclude, limit as i64, offset as i64],
            |row| {
                let note = LinkingNote {
                    path: row.get(0)?,
                    title: row.get(1)?,
                    body: row.get(2)?,
                };
                Ok((note, RevHash::from_stored(row.get(3)?)))
            },
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Notes that `path` links to and that exist, by path, templates left out; links match
    // ASCII case-insensitively.
    pub fn linked_notes(&self, path: &VaultPath) -> Result<Vec<NoteListing>> {
        let mut statement = self.conn.prepare(
            "SELECT DISTINCT n.path, n.title, n.icon
             FROM notes src JOIN links l ON l.note_id = src.id
             JOIN notes n ON n.path = (l.dst_slug || '.md') COLLATE NOCASE
             WHERE src.path = ?1 AND NOT n.template ORDER BY n.path",
        )?;
        let rows = statement.query_map([path.as_str()], listing)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // The issues the note at `path` references, each once, in the order first written.
    pub fn gh_refs_in(&self, path: &str) -> Result<Vec<IssueRef>> {
        let mut statement = self.conn.prepare(
            "SELECT g.repo, g.number FROM gh_refs g JOIN notes n ON n.id = g.note_id
             WHERE n.path = ?1 ORDER BY g.rowid",
        )?;
        let rows = statement.query_map([path], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut issues: Vec<IssueRef> = Vec::new();
        for row in rows {
            let (repo, number) = row?;
            let issue = IssueRef::parse(&format!("{repo}#{number}"));
            if let Some(issue) = issue.filter(|issue| !issues.contains(issue)) {
                issues.push(issue);
            }
        }
        Ok(issues)
    }

    // Repositories any note references, each once ignoring case, by name.
    pub fn gh_repos(&self) -> Result<Vec<RepoName>> {
        let mut statement = self
            .conn
            .prepare("SELECT DISTINCT repo FROM gh_refs ORDER BY repo")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut repos = Vec::new();
        for row in rows {
            repos.extend(RepoName::parse(&row?));
        }
        Ok(repos)
    }

    // Notes referencing `issue`, templates included, by path.
    pub fn notes_referencing(&self, issue: &IssueRef) -> Result<Vec<String>> {
        let mut statement = self.conn.prepare(
            "SELECT DISTINCT n.path FROM gh_refs g JOIN notes n ON n.id = g.note_id
             WHERE g.repo = ?1 AND g.number = ?2 ORDER BY n.path",
        )?;
        let rows = statement.query_map(
            params![issue.repo.as_str(), issue.number.to_string()],
            |row| row.get(0),
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Notes linking into the space `space`, templates included, by path.
    pub fn notes_linking_space(&self, space: &str) -> Result<Vec<String>> {
        let mut statement = self.conn.prepare(
            "SELECT DISTINCT n.path FROM space_links s JOIN notes n ON n.id = s.note_id
             WHERE s.space = ?1 ORDER BY n.path",
        )?;
        let rows = statement.query_map([space], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Paths of the notes anywhere under `folder`, last path first.
    pub fn note_paths_under(&self, folder: &str) -> Result<Vec<String>> {
        let mut statement = self.conn.prepare(
            "SELECT path FROM notes WHERE path LIKE ?1 ESCAPE '\\' AND type IS NOT 'attachment'
             ORDER BY path DESC",
        )?;
        let under = format!("{}/%", escape_like(folder));
        let rows = statement.query_map([under], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn stamp(&self, path: &str) -> Result<Option<FileStamp>> {
        Ok(self
            .conn
            .query_row(
                "SELECT rev_hash, mtime, size FROM notes WHERE path = ?1",
                [path],
                |row| {
                    Ok(FileStamp {
                        rev_hash: RevHash::from_stored(row.get(0)?),
                        mtime: row.get(1)?,
                        size: row.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    // Display name from the first note, by path, that embeds `path` with one.
    pub fn embed_alias(&self, path: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT e.alias FROM embeds e JOIN notes n ON n.id = e.note_id
                 WHERE e.attachment_path = ?1 AND e.alias IS NOT NULL
                 ORDER BY n.path LIMIT 1",
                [path],
                |row| row.get(0),
            )
            .optional()?)
    }

    // Every indexed note, by path.
    pub fn notes(&self) -> Result<Vec<NoteListing>> {
        let mut statement = self.conn.prepare(
            "SELECT path, title, icon FROM notes WHERE type IS NOT 'attachment' ORDER BY path",
        )?;
        let rows = statement.query_map([], listing)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // The notes directly in `folder` ('' for the top level), by title, at most `limit`;
    // templates and attachments are left out. A range over `path`'s unique index, so a
    // folder costs its own notes, not the vault's.
    pub fn folder_notes(&self, folder: &str, limit: usize) -> Result<Vec<FolderNote>> {
        let (from, to, start) = folder_range(folder);
        let mut statement = self.conn.prepare(
            "SELECT path, title, icon, rev_hash, properties FROM notes
             WHERE path >= ?1 AND (?2 IS NULL OR path < ?2)
               AND instr(substr(path, ?3), '/') = 0
               AND NOT template AND type IS NOT 'attachment'
             ORDER BY title COLLATE NOCASE, path LIMIT ?4",
        )?;
        let rows = statement.query_map(params![from, to, start, limit as i64], |row| {
            Ok(FolderNote {
                path: row.get(0)?,
                title: row.get(1)?,
                icon: row.get(2)?,
                rev_hash: RevHash::from_stored(row.get(3)?),
                properties: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // What a gallery card of each note directly in `folder` shows, by path: the start of its
    // body and the first picture it embeds. Same range as `folder_notes`.
    pub fn folder_previews(&self, folder: &str) -> Result<HashMap<String, NotePreview>> {
        let (from, to, start) = folder_range(folder);
        let mut statement = self.conn.prepare(
            "SELECT n.path, substr(f.body, 1, ?4),
                    (SELECT e.attachment_path FROM embeds e WHERE e.note_id = n.id
                       AND lower(substr(e.attachment_path, -4)) IN
                           ('.png', '.jpg', 'jpeg', '.gif', 'webp', '.svg')
                     ORDER BY e.rowid LIMIT 1)
             FROM notes n JOIN notes_fts f ON f.rowid = n.id
             WHERE n.path >= ?1 AND (?2 IS NULL OR n.path < ?2)
               AND instr(substr(n.path, ?3), '/') = 0
               AND NOT n.template AND n.type IS NOT 'attachment'",
        )?;
        let rows = statement.query_map(params![from, to, start, PREVIEW_BODY_CHARS], |row| {
            let preview = NotePreview {
                body: row.get(1)?,
                image: row.get(2)?,
            };
            Ok((row.get::<_, String>(0)?, preview))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // The note at exactly `path`, as lists show it.
    pub fn note_listing(&self, path: &str) -> Result<Option<NoteListing>> {
        let note = self
            .conn
            .query_row(
                "SELECT path, title, icon FROM notes WHERE path = ?1 AND type IS NOT 'attachment'",
                [path],
                listing,
            )
            .optional()?;
        Ok(note)
    }

    // Events on any day from `from` to `to` (`YYYY-MM-DD`, inclusive), by start day, all-day
    // first, then by time and title. Templates hold no events or tasks, and a calendar
    // page's own date makes no event.
    pub fn events_between(&self, from: &str, to: &str) -> Result<Vec<CalendarEvent>> {
        let mut statement = self.conn.prepare(
            "SELECT n.path, n.title, n.icon, e.date, e.end_date, e.time, e.end_time
             FROM events e JOIN notes n ON n.id = e.note_id
             WHERE e.date <= ?2 AND e.end_date >= ?1 AND NOT n.template
               AND json_type(n.properties, '$.calendar') IS NOT 'true'
             ORDER BY e.date, e.time, n.title LIMIT ?3",
        )?;
        let rows = statement.query_map(params![from, to, CALENDAR_LIMIT], |row| {
            Ok(CalendarEvent {
                path: row.get(0)?,
                title: row.get(1)?,
                icon: row.get(2)?,
                dates: EventDates {
                    date: row.get(3)?,
                    end: row.get(4)?,
                    time: row.get(5)?,
                    end_time: row.get(6)?,
                },
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Pages with `calendar: true`, by path; `color` only when it is text. Templates aren't
    // calendars.
    pub fn calendars(&self) -> Result<Vec<CalendarPage>> {
        let mut statement = self.conn.prepare(
            "SELECT path, title, icon,
                    CASE WHEN json_type(properties, '$.color') = 'text'
                         THEN json_extract(properties, '$.color') END
             FROM notes
             WHERE json_type(properties, '$.calendar') = 'true' AND NOT template
             ORDER BY path LIMIT ?1",
        )?;
        let rows = statement.query_map([CALENDAR_LIMIT], |row| {
            Ok(CalendarPage {
                path: row.get(0)?,
                title: row.get(1)?,
                icon: row.get(2)?,
                color: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Tasks due from `from` to `to` (inclusive), by day, page title, then line.
    pub fn tasks_between(&self, from: &str, to: &str) -> Result<Vec<CalendarTask>> {
        let mut statement = self.conn.prepare(
            "SELECT n.path, n.title, n.rev_hash, t.line, t.text, t.due, t.done
             FROM tasks t JOIN notes n ON n.id = t.note_id
             WHERE t.due BETWEEN ?1 AND ?2 AND NOT n.template
             ORDER BY t.due, n.title, n.path, t.line LIMIT ?3",
        )?;
        let rows = statement.query_map(params![from, to, CALENDAR_LIMIT], calendar_task)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Tasks not done and due before `day`, oldest first, then by page title and line.
    pub fn overdue_tasks(&self, day: &str) -> Result<Vec<CalendarTask>> {
        let mut statement = self.conn.prepare(
            "SELECT n.path, n.title, n.rev_hash, t.line, t.text, t.due, t.done
             FROM tasks t JOIN notes n ON n.id = t.note_id
             WHERE t.done = 0 AND t.due < ?1 AND NOT n.template
             ORDER BY t.due, n.title, n.path, t.line LIMIT ?2",
        )?;
        let rows = statement.query_map(params![day, CALENDAR_LIMIT], calendar_task)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Task lines matching `query`: open ones first, then by due day (undated last), page
    // title and line. Templates hold no tasks.
    pub fn tasks(&self, query: &TaskQuery) -> Result<Vec<ListedTask>> {
        // 0 any due day, 1 none, 2 one from `from` to `to` (either open-ended).
        let (due_mode, from, to) = match query.due {
            DueFilter::Any => (0, None, None),
            DueFilter::None => (1, None, None),
            DueFilter::Within { from, to } => (2, from, to),
        };
        let done = match query.status {
            TaskStatus::Open => Some(false),
            TaskStatus::Done => Some(true),
            TaskStatus::Any => None,
        };
        let mut statement = self.conn.prepare(
            "SELECT n.path, n.title, n.icon, n.rev_hash, t.line, t.text, t.done, t.due,
                    t.scheduled, t.start, t.priority, t.tags
             FROM tasks t JOIN notes n ON n.id = t.note_id
             WHERE NOT n.template
               AND (?1 IS NULL OR t.done = ?1)
               AND CASE ?2
                   WHEN 0 THEN 1
                   WHEN 1 THEN t.due IS NULL
                   ELSE t.due IS NOT NULL AND (?3 IS NULL OR t.due >= ?3)
                        AND (?4 IS NULL OR t.due <= ?4)
               END
               AND (?5 IS NULL OR n.path = ?5)
               AND (?6 IS NULL OR instr(' ' || t.tags || ' ', ' ' || ?6 || ' ') > 0)
             ORDER BY t.done, t.due IS NULL, t.due, n.title COLLATE NOCASE, n.path, t.line
             LIMIT ?7",
        )?;
        let tag = query.tag.map(str::to_lowercase);
        let rows = statement.query_map(
            params![
                done,
                due_mode,
                from,
                to,
                query.page,
                tag,
                query.limit as i64,
            ],
            |row| {
                let priority: Option<String> = row.get(10)?;
                let tags: String = row.get(11)?;
                Ok(ListedTask {
                    path: row.get(0)?,
                    title: row.get(1)?,
                    icon: row.get(2)?,
                    rev_hash: RevHash::from_stored(row.get(3)?),
                    task: Task {
                        line: row.get::<_, i64>(4)? as usize,
                        text: row.get(5)?,
                        done: row.get(6)?,
                        due: row.get(7)?,
                        scheduled: row.get(8)?,
                        start: row.get(9)?,
                        priority: priority.as_deref().and_then(Priority::parse),
                        tags: tags.split_whitespace().map(str::to_owned).collect(),
                    },
                })
            },
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Attachment paths the indexed note `path` embeds.
    pub fn embeds_of(&self, path: &str) -> Result<Vec<String>> {
        let mut statement = self.conn.prepare(
            "SELECT DISTINCT e.attachment_path FROM embeds e JOIN notes n ON n.id = e.note_id
             WHERE n.path = ?1",
        )?;
        let rows = statement.query_map([path], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // First note, by path, that embeds the attachment at `path`, as `(path, title)`.
    pub fn embedding_note(&self, path: &str) -> Result<Option<(String, String)>> {
        let note = self
            .conn
            .query_row(
                "SELECT n.path, n.title FROM embeds e JOIN notes n ON n.id = e.note_id
                 WHERE e.attachment_path = ?1 ORDER BY n.path LIMIT 1",
                [path],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        Ok(note)
    }

    // Notes holding page id `id`, by path.
    pub fn pages_with_id(&self, id: &str) -> Result<Vec<String>> {
        let mut statement = self
            .conn
            .prepare("SELECT path FROM notes WHERE page_id = ?1 ORDER BY path")?;
        let rows = statement.query_map([id], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Notes whose path starts with `prefix`, by path; a range over `path`'s unique index.
    pub fn notes_with_prefix(&self, prefix: &str) -> Result<Vec<String>> {
        let mut statement = self.conn.prepare(
            "SELECT path FROM notes WHERE path >= ?1 AND path < ?2
               AND type IS NOT 'attachment' ORDER BY path",
        )?;
        let rows = statement.query_map(params![prefix, prefix_end(prefix)], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // `(note, attachment)` for each embed in a note whose path starts with `prefix`.
    pub fn embeds_with_prefix(&self, prefix: &str) -> Result<Vec<(String, String)>> {
        let mut statement = self.conn.prepare(
            "SELECT DISTINCT n.path, e.attachment_path FROM embeds e JOIN notes n ON n.id = e.note_id
             WHERE n.path >= ?1 AND n.path < ?2",
        )?;
        let rows = statement.query_map(params![prefix, prefix_end(prefix)], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Renames an indexed entry, leaving its text alone; a no-op when unchanged.
    pub fn retitle(&mut self, path: &str, title: &str) -> Result<()> {
        let stale: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM notes WHERE path = ?1 AND title IS NOT ?2",
                params![path, title],
                |row| row.get(0),
            )
            .optional()?;
        let Some(id) = stale else {
            return Ok(());
        };
        let tx = self.write_transaction()?;
        tx.execute(
            "UPDATE notes SET title = ?2 WHERE id = ?1",
            params![id, title],
        )?;
        tx.execute(
            "UPDATE notes_fts SET title = ?2 WHERE rowid = ?1",
            params![id, title],
        )?;
        tx.execute(
            "UPDATE notes_cjk SET title = ?2 WHERE rowid = ?1",
            params![id, title],
        )?;
        tx.commit()?;
        Ok(())
    }

    // Locks up front; a read upgraded to a write fails at once in WAL mode.
    fn write_transaction(&mut self) -> rusqlite::Result<Transaction<'_>> {
        self.conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
    }

    // Rows of HIT_COLUMNS then the snippet.
    fn hits(&self, sql: &str, params: impl rusqlite::Params) -> Result<Vec<SearchHit>> {
        let mut statement = self.conn.prepare(sql)?;
        let rows = statement.query_map(params, |row| {
            let policy: String = row.get(4)?;
            Ok(SearchHit {
                path: row.get(0)?,
                title: row.get(1)?,
                note_type: row.get(2)?,
                status: row.get(3)?,
                write_policy: WritePolicy::parse(&policy).unwrap_or(WritePolicy::HumanLocked),
                open_reviews: row.get::<_, i64>(5)? as usize,
                rev_hash: RevHash::from_stored(row.get(6)?),
                snippet: row.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // An attachment's indexed text and hash; None until it is indexed.
    pub fn attachment_text(&self, path: &str) -> Result<Option<(String, RevHash)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT f.body, n.rev_hash FROM notes n JOIN notes_fts f ON f.rowid = n.id
                 WHERE n.path = ?1 AND n.type = 'attachment'",
                [path],
                |row| Ok((row.get(0)?, RevHash::from_stored(row.get(1)?))),
            )
            .optional()?)
    }
}

fn recreate(file: &Path) -> Result<Connection> {
    for suffix in ["", "-wal", "-shm"] {
        let mut name = file.as_os_str().to_owned();
        name.push(suffix);
        match fs::remove_file(&name) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
    }
    let conn = Connection::open(file)?;
    conn.execute_batch(SCHEMA)?;
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    Ok(conn)
}

// The path range of the notes under `folder`, and where their names start (1-based).
fn folder_range(folder: &str) -> (String, Option<String>, i64) {
    let (from, to) = match folder {
        "" => (String::new(), None),
        // '0' sorts right after '/', so the range holds exactly the paths under it.
        folder => (format!("{folder}/"), Some(format!("{folder}0"))),
    };
    let start = from.chars().count() as i64 + 1;
    (from, to, start)
}

// Above every string starting with `prefix`.
fn prefix_end(prefix: &str) -> String {
    format!("{prefix}\u{10FFFF}")
}

fn note_id(tx: &Transaction, path: &str) -> Result<Option<i64>> {
    Ok(tx
        .query_row("SELECT id FROM notes WHERE path = ?1", [path], |row| {
            row.get(0)
        })
        .optional()?)
}

// A row of path, title and icon as a note listing.
fn listing(row: &Row) -> rusqlite::Result<NoteListing> {
    Ok(NoteListing {
        path: row.get(0)?,
        title: row.get(1)?,
        icon: row.get(2)?,
    })
}

// A row of path, title, rev_hash, line, text, date and done as a calendar task.
fn calendar_task(row: &Row) -> rusqlite::Result<CalendarTask> {
    Ok(CalendarTask {
        path: row.get(0)?,
        title: row.get(1)?,
        rev_hash: RevHash::from_stored(row.get(2)?),
        task: DatedTask {
            line: row.get::<_, i64>(3)? as usize,
            text: row.get(4)?,
            date: row.get(5)?,
            done: row.get(6)?,
        },
    })
}

fn delete_rows(tx: &Transaction, id: i64) -> Result<()> {
    for sql in [
        "DELETE FROM notes_fts WHERE rowid = ?1",
        "DELETE FROM notes_cjk WHERE rowid = ?1",
        "DELETE FROM links WHERE note_id = ?1",
        "DELETE FROM gh_refs WHERE note_id = ?1",
        "DELETE FROM space_links WHERE note_id = ?1",
        "DELETE FROM embeds WHERE note_id = ?1",
        "DELETE FROM observations WHERE note_id = ?1",
        "DELETE FROM events WHERE note_id = ?1",
        "DELETE FROM tasks WHERE note_id = ?1",
        "DELETE FROM notes WHERE id = ?1",
    ] {
        tx.execute(sql, [id])?;
    }
    Ok(())
}

// Quotes every term so user text is never FTS syntax; the last term matches as a prefix.
// Terms without letters or digits are dropped, as the word index holds no such words.
fn fts_query(query: &str) -> Option<String> {
    let terms: Vec<String> = query
        .split_whitespace()
        .filter(|term| term.chars().any(char::is_alphanumeric))
        .map(quote_phrase)
        .collect();
    let last = terms.last()?;
    let mut quoted = terms[..terms.len() - 1].to_vec();
    quoted.push(format!("{last}*"));
    Some(quoted.join(" "))
}

fn quote_phrase(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

// Where a page may match a search: at the words that start as one of its terms, or in the trigram
// index at any letter that does.
struct Matches {
    starts: Vec<Vec<char>>,
    by_letter: bool,
}

impl Matches {
    fn of(terms: &[&str], by_letter: bool) -> Self {
        let mut matches = Self {
            starts: Vec::new(),
            by_letter,
        };
        let first = |term: &&str| matches.places(term).next().map(|word| matches.start(word));
        let starts = terms.iter().filter_map(first).collect();
        matches.starts = starts;
        matches
    }

    fn places<'a>(&self, text: &'a str) -> impl Iterator<Item = &'a str> + use<'a> {
        let by_letter = self.by_letter;
        text.split_inclusive(move |c: char| by_letter || !c.is_alphanumeric())
            .map(move |word| match by_letter {
                true => word,
                false => word.trim_end_matches(|c: char| !c.is_alphanumeric()),
            })
            .filter(|word| !word.is_empty())
    }

    // Two letters, which stemming keeps but for a `y` it makes an `i`.
    fn start(&self, word: &str) -> Vec<char> {
        let letters = word.chars().take(2).flat_map(char::to_lowercase);
        letters.map(|c| if c == 'y' { 'i' } else { c }).collect()
    }

    fn may_match(&self, word: &str) -> bool {
        let start = self.start(word);
        // The word index drops accents, so such a letter may be any.
        let is_like =
            |a: &char, b: &char| a == b || !self.by_letter && !(a.is_ascii() && b.is_ascii());
        self.starts
            .iter()
            .any(|wanted| start.iter().zip(wanted).all(|(a, b)| is_like(a, b)))
    }

    // How many words SQLite may go through for a snippet of `text`.
    fn snippet_cost(&self, text: &str) -> usize {
        let matched = self.places(text).filter(|word| self.may_match(word));
        matched.count() * self.places(text).count()
    }

    fn first_snippet(&self, text: &str) -> String {
        let at = |word: &str| word.as_ptr() as usize - text.as_ptr() as usize;
        let start = self.places(text).find(|word| self.may_match(word));
        let start = start.map_or(0, at);
        let last = self.places(&text[start..]).nth(SNIPPET_WORDS - 1);
        let end = last.map_or(text.len(), |word| at(word) + word.len());
        let before = if start > 0 { "…" } else { "" };
        let after = if end < text.len() { "…" } else { "" };
        format!("{before}{}{after}", &text[start..end])
    }
}

fn escape_like(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

pub(crate) fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF // Hiragana, Katakana.
        | 0x3400..=0x4DBF // CJK Extension A.
        | 0x4E00..=0x9FFF // CJK Unified Ideographs.
        | 0xAC00..=0xD7AF // Hangul syllables.
        | 0xF900..=0xFAFF // CJK Compatibility Ideographs.
    )
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn index_note(db: &mut IndexDb, path: &str, text: &str) {
        let path = VaultPath::parse(path).unwrap();
        let facts = NoteFacts::extract(&path, text);
        let stamp = FileStamp {
            rev_hash: RevHash::of(text.as_bytes()),
            mtime: 1,
            size: text.len() as i64,
        };
        db.upsert(&path, &facts, &stamp).unwrap();
    }

    fn open() -> (tempfile::TempDir, IndexDb) {
        let dir = tempfile::tempdir().unwrap();
        let db = IndexDb::open(&dir.path().join("index.db")).unwrap();
        (dir, db)
    }

    fn paths(hits: Vec<SearchHit>) -> Vec<String> {
        hits.into_iter().map(|hit| hit.path).collect()
    }

    #[test]
    fn searches_with_title_ranked_first_and_prefix_matching() {
        let (_dir, mut db) = open();
        index_note(
            &mut db,
            "a.md",
            "---\ntitle: Notes\n---\nConsensus appears in the body.\n",
        );
        index_note(&mut db, "b.md", "---\ntitle: Consensus\n---\nBody.\n");
        assert_eq!(
            paths(db.search("consensus", 10).unwrap()),
            vec!["b.md", "a.md"]
        );
        assert_eq!(paths(db.search("consen", 10).unwrap()).len(), 2);
        assert!(db.search("\"unbalanced (", 10).unwrap().is_empty());
        assert!(db.search("   ", 10).unwrap().is_empty());
    }

    #[test]
    fn a_page_full_of_matches_is_searched_at_once_and_shows_the_first() {
        let (_dir, mut db) = open();
        let long = format!("Start here. {}", "plan ".repeat(100_000));
        index_note(&mut db, "a.md", &long);
        index_note(
            &mut db,
            "b.md",
            &format!("看 {}", "会议记录".repeat(50_000)),
        );
        index_note(&mut db, "c.md", &format!("plans {}", "x".repeat(5_000)));
        index_note(&mut db, "d.md", "One small plan in few words.\n");
        let started = Instant::now();
        let snippets: HashMap<String, String> = ["plan", "会议记", "small"]
            .iter()
            .flat_map(|query| db.search(query, 10).unwrap())
            .map(|hit| (hit.path, hit.snippet))
            .collect();
        // SQLite's own take minutes here.
        assert!(started.elapsed() < Duration::from_secs(5));
        let words = ["plan"; 12].join(" ");
        assert_eq!(snippets["a.md"], format!("…{words}…"));
        assert_eq!(snippets["b.md"], format!("…{}…", "会议记录".repeat(3)));
        assert!(snippets["c.md"].starts_with("plans x"));
        assert_eq!(snippets["c.md"].chars().count(), 301);
        assert_eq!(snippets["d.md"], "One small plan in few words.\n");
    }

    #[test]
    fn search_for_punctuation_or_emoji_only_text_matches_it_literally() {
        let (_dir, mut db) = open();
        index_note(
            &mut db,
            "a.md",
            "---\ntitle: Arrows\n---\nAlpha -> beta!!! 🙂 👍 ❤️ 👨\u{200d}👩\u{200d}👧\n",
        );
        index_note(
            &mut db,
            "b.md",
            "---\ntitle: Plain\n---\nNo symbols here.\n",
        );
        index_note(&mut db, "c.md", "---\ntitle: Done 👍\n---\nBody.\n");
        for query in ["!!!", "->", "🙂", "❤️", "👨\u{200d}👩\u{200d}👧", "-> 🙂"] {
            assert_eq!(
                paths(db.search(query, 10).unwrap()),
                vec!["a.md"],
                "{query:?}"
            );
        }
        assert_eq!(paths(db.search("👍", 10).unwrap()), vec!["c.md", "a.md"]);
        let hit = &db.search("->", 10).unwrap()[0];
        assert!(
            hit.snippet.starts_with("Alpha -> beta"),
            "{:?}",
            hit.snippet
        );
        for query in ["#", "...", "🎉", "-> 🎉", "\"", "%", "_", "* ^ :"] {
            assert!(db.search(query, 10).unwrap().is_empty(), "{query:?}");
        }
    }

    #[test]
    fn search_ignores_symbol_terms_beside_words_and_control_characters() {
        let (_dir, mut db) = open();
        index_note(&mut db, "a.md", "---\ntitle: Alpha\n---\nBody.\n");
        index_note(&mut db, "b.md", "---\ntitle: Beta 🙂\n---\nBody.\n");
        assert_eq!(paths(db.search("alpha -", 10).unwrap()), vec!["a.md"]);
        assert!(db.search("alpha - beta", 10).unwrap().is_empty());
        assert_eq!(paths(db.search("- beta 🎉", 10).unwrap()), vec!["b.md"]);
        assert_eq!(paths(db.search("alpha!!!", 10).unwrap()), vec!["a.md"]);
        assert_eq!(paths(db.search("alpha\u{0}", 10).unwrap()), vec!["a.md"]);
        assert!(db.search("\u{0}", 10).unwrap().is_empty());
        assert!(db.search("\u{0}\u{0}", 10).unwrap().is_empty());
    }

    #[test]
    fn search_filters_by_type_and_status_and_carries_each_hits_facts() {
        let (_dir, mut db) = open();
        let essay = "---\ntitle: Raft\ntype: essay\nstatus: draft\nwrite_policy: review_only\n---\nConsensus.\n";
        index_note(&mut db, "essay.md", essay);
        index_note(
            &mut db,
            "plan.md",
            "---\ntitle: Plan\ntype: project\nstatus: active\n---\nConsensus.\n",
        );
        index_note(&mut db, "loose.md", "Consensus without frontmatter.\n");

        let hits = db
            .search_filtered("consensus", &SearchFilter::default(), 10)
            .unwrap();
        assert_eq!(hits.len(), 3);
        let filtered = |note_type, status| {
            let filter = SearchFilter {
                note_type,
                status,
                under: None,
            };
            paths(db.search_filtered("consensus", &filter, 10).unwrap())
        };
        assert_eq!(filtered(Some("essay"), None), vec!["essay.md"]);
        assert_eq!(filtered(None, Some("active")), vec!["plan.md"]);
        assert_eq!(
            filtered(Some("essay"), Some("active")),
            Vec::<String>::new()
        );
        // A prefix keeps to paths starting with it, `_` and `%` matching only themselves.
        let under = |prefix| {
            let filter = SearchFilter {
                under: Some(prefix),
                ..SearchFilter::default()
            };
            paths(db.search_filtered("consensus", &filter, 10).unwrap())
        };
        assert_eq!(under("pla"), vec!["plan.md"]);
        assert_eq!(under("p_an"), Vec::<String>::new());

        let hit = &db
            .search_filtered("raft", &SearchFilter::default(), 10)
            .unwrap()[0];
        assert_eq!(hit.note_type.as_deref(), Some("essay"));
        assert_eq!(hit.status.as_deref(), Some("draft"));
        assert_eq!(hit.write_policy, WritePolicy::ReviewOnly);
        assert_eq!(hit.open_reviews, 0);
        assert_eq!(hit.rev_hash, RevHash::of(essay.as_bytes()));
    }

    #[test]
    fn search_leaves_out_notes_under_templates() {
        let (_dir, mut db) = open();
        let text = "---\ntitle: Daily 會議記錄\n---\nStandup agenda.\n";
        index_note(&mut db, "templates/daily.md", text);
        index_note(&mut db, "Templates/weekly.md", text);
        index_note(&mut db, "notes/templates/daily.md", text);
        index_note(&mut db, "templates-guide.md", text);
        let kept = vec!["notes/templates/daily.md", "templates-guide.md"];
        let mut found = paths(db.search("standup", 10).unwrap());
        found.sort();
        assert_eq!(found, kept);
        let mut found = paths(db.search("會議記錄", 10).unwrap());
        found.sort();
        assert_eq!(found, kept);
        let mut found = paths(db.search("會", 10).unwrap());
        found.sort();
        assert_eq!(found, kept);
        let filter = SearchFilter::default();
        assert_eq!(db.search_filtered("agenda", &filter, 10).unwrap().len(), 2);
    }

    #[test]
    fn folder_notes_are_the_folders_own_pages_by_title() {
        let (_dir, mut db) = open();
        for (path, title) in [
            ("tasks.md", "Tasks"),
            ("tasks/b.md", "beta"),
            ("tasks/a.md", "Alpha"),
            ("tasks/a/deeper.md", "Deeper"),
            ("tasks0.md", "Beside"),
            ("tasks-x/c.md", "Other folder"),
            ("Templates/daily.md", "Daily"),
        ] {
            index_note(
                &mut db,
                path,
                &format!("---\ntitle: {title}\nstatus: done\n---\n"),
            );
        }
        let listed = |folder: &str, limit| -> Vec<String> {
            let notes = db.folder_notes(folder, limit).unwrap();
            notes.into_iter().map(|note| note.title).collect()
        };
        assert_eq!(listed("tasks", 10), ["Alpha", "beta"]);
        assert_eq!(listed("tasks", 1), ["Alpha"]);
        assert_eq!(listed("", 10), ["Beside", "Tasks"]);
        assert!(listed("Templates", 10).is_empty());
        let note = &db.folder_notes("tasks", 1).unwrap()[0];
        assert_eq!(note.path, "tasks/a.md");
        let properties: serde_json::Value = serde_json::from_str(&note.properties).unwrap();
        assert_eq!(
            properties,
            serde_json::json!({ "title": "Alpha", "status": "done" })
        );
    }

    #[test]
    fn calendars_are_pages_with_calendar_true_and_their_own_date_is_no_event() {
        let (_dir, mut db) = open();
        let notes = [
            (
                "family.md",
                "---\ntitle: Family\ncalendar: true\ncolor: teal\ndate: 2026-12-07\n---\n",
            ),
            ("family/dinner.md", "---\ndate: 2026-12-07\n---\n"),
            ("work.md", "---\ncalendar: true\ncolor: 3\n---\n"),
            ("quoted.md", "---\ncalendar: \"true\"\n---\n"),
            ("off.md", "---\ncalendar: false\ndate: 2026-12-07\n---\n"),
            ("Templates/cal.md", "---\ncalendar: true\n---\n"),
        ];
        for (path, text) in notes {
            index_note(&mut db, path, text);
        }
        let calendars = db.calendars().unwrap();
        let listed: Vec<(&str, &str, Option<&str>)> = calendars
            .iter()
            .map(|c| (c.path.as_str(), c.title.as_str(), c.color.as_deref()))
            .collect();
        assert_eq!(
            listed,
            [
                ("family.md", "Family", Some("teal")),
                ("work.md", "work", None)
            ]
        );
        let events = db.events_between("2026-12-07", "2026-12-07").unwrap();
        let mut paths: Vec<&str> = events.iter().map(|e| e.path.as_str()).collect();
        paths.sort();
        assert_eq!(paths, ["family/dinner.md", "off.md"]);
    }

    #[test]
    fn links_and_calendar_leave_out_templates_but_backlinks_keep_them() {
        let (_dir, mut db) = open();
        let text = "---\ndate: 2026-12-07\n---\nSee [[plan]] and [[Templates/daily]].\n- [ ] Pay 📅 2026-12-01\n";
        index_note(&mut db, "Templates/daily.md", text);
        index_note(&mut db, "notes/templates/daily.md", text);
        index_note(&mut db, "plan.md", "See [[templates/daily]].\n");
        let plan = VaultPath::parse("plan.md").unwrap();
        let kept = "notes/templates/daily.md";

        let linking: Vec<String> = db
            .linking_notes(&plan)
            .unwrap()
            .into_iter()
            .map(|note| note.path)
            .collect();
        assert_eq!(linking, vec![kept]);
        assert_eq!(
            db.backlinks(&plan).unwrap(),
            vec!["Templates/daily.md", kept]
        );
        assert!(db.linked_notes(&plan).unwrap().is_empty());

        let events = db.events_between("2026-12-07", "2026-12-07").unwrap();
        assert_eq!(
            events.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(),
            vec![kept]
        );
        let tasks = db.tasks_between("2026-12-01", "2026-12-01").unwrap();
        assert_eq!(
            tasks.iter().map(|t| t.path.as_str()).collect::<Vec<_>>(),
            vec![kept]
        );
        let overdue = db.overdue_tasks("2026-12-07").unwrap();
        assert_eq!(
            overdue.iter().map(|t| t.path.as_str()).collect::<Vec<_>>(),
            vec![kept]
        );
    }

    #[test]
    fn searches_cjk_text() {
        let (_dir, mut db) = open();
        index_note(
            &mut db,
            "zh.md",
            "---\ntitle: 會議\n---\n我們討論了分散式共識演算法。\n",
        );
        index_note(
            &mut db,
            "ja.md",
            "---\ntitle: メモ\n---\n分散システムの設計。\n",
        );
        assert_eq!(paths(db.search("共識演算", 10).unwrap()), vec!["zh.md"]);
        assert_eq!(paths(db.search("分散", 10).unwrap()), Vec::<String>::new());
        assert_eq!(paths(db.search("會議", 10).unwrap()), vec!["zh.md"]);
    }

    #[test]
    fn a_cjk_search_finds_words_apart() {
        let (_dir, mut db) = open();
        index_note(
            &mut db,
            "zh.md",
            "---\ntitle: 會議紀錄\n---\n共識演算法的討論，以及分散式系統。\n",
        );
        index_note(
            &mut db,
            "other.md",
            "---\ntitle: 筆記\n---\n共識演算法的討論。\n",
        );
        assert_eq!(
            paths(db.search("共識演算 分散式", 10).unwrap()),
            vec!["zh.md"]
        );
        assert_eq!(
            paths(db.search("共識演算 會議", 10).unwrap()),
            vec!["zh.md"]
        );
        assert_eq!(paths(db.search("會議 紀錄", 10).unwrap()), vec!["zh.md"]);
        assert!(db.search("共識演算 不存在", 10).unwrap().is_empty());
    }

    #[test]
    fn a_mixed_cjk_and_latin_search_needs_both() {
        let (_dir, mut db) = open();
        index_note(
            &mut db,
            "both.md",
            "---\ntitle: Notes\n---\nThe API needs a 設計方案 first.\n",
        );
        index_note(&mut db, "cjk.md", "---\ntitle: Plan\n---\n設計方案 only.\n");
        index_note(&mut db, "latin.md", "---\ntitle: Api\n---\nAPI only.\n");
        assert_eq!(
            paths(db.search("api 設計方案", 10).unwrap()),
            vec!["both.md"]
        );
    }

    #[test]
    fn upsert_replaces_and_remove_deletes() {
        let (_dir, mut db) = open();
        index_note(&mut db, "a.md", "Old words [[x]]\n");
        index_note(&mut db, "a.md", "New words\n");
        assert!(db.search("old", 10).unwrap().is_empty());
        assert_eq!(paths(db.search("new", 10).unwrap()), vec!["a.md"]);
        assert!(
            db.backlinks(&VaultPath::parse("x.md").unwrap())
                .unwrap()
                .is_empty()
        );

        db.remove("a.md").unwrap();
        assert!(db.search("new", 10).unwrap().is_empty());
        assert!(db.stamps().unwrap().is_empty());
    }

    #[test]
    fn finds_backlinks_case_insensitively() {
        let (_dir, mut db) = open();
        index_note(&mut db, "a.md", "See [[Projects/X]].\n");
        index_note(
            &mut db,
            "b.md",
            "See [[projects/x|alias]] and [[projects/x#Part]].\n",
        );
        index_note(&mut db, "c.md", "See [[projects/y]].\n");
        let target = VaultPath::parse("projects/x.md").unwrap();
        assert_eq!(db.backlinks(&target).unwrap(), vec!["a.md", "b.md"]);
        let linking = db.linking_notes(&target).unwrap();
        assert_eq!(
            linking
                .iter()
                .map(|note| (note.path.as_str(), note.body.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("a.md", "See [[Projects/X]].\n"),
                (
                    "b.md",
                    "See [[projects/x|alias]] and [[projects/x#Part]].\n"
                ),
            ],
        );
    }

    #[test]
    fn indexes_gh_refs_apart_from_note_links() {
        let (_dir, mut db) = open();
        index_note(
            &mut db,
            "plan.md",
            "- [[gh:o/r#2]]\n- [[gh:o/r#1]] then [[gh:O/R#2|again]]\n`[[gh:o/r#3]]`\n",
        );
        index_note(&mut db, "other.md", "See [[gh:o/r#1]] and [[plan]].\n");
        let issue = |text| IssueRef::parse(text).unwrap();

        assert_eq!(
            db.gh_refs_in("plan.md").unwrap(),
            vec![issue("o/r#2"), issue("o/r#1")],
        );
        assert!(db.gh_refs_in("missing.md").unwrap().is_empty());
        assert_eq!(
            db.notes_referencing(&issue("O/r#1")).unwrap(),
            vec!["other.md", "plan.md"],
        );
        assert!(db.notes_referencing(&issue("o/r#3")).unwrap().is_empty());
        let plan = VaultPath::parse("plan.md").unwrap();
        assert_eq!(db.backlinks(&plan).unwrap(), vec!["other.md"]);

        index_note(&mut db, "plan.md", "No refs now.\n");
        assert_eq!(
            db.notes_referencing(&issue("o/r#1")).unwrap(),
            vec!["other.md"],
        );
        db.remove("other.md").unwrap();
        assert!(db.notes_referencing(&issue("o/r#1")).unwrap().is_empty());
    }

    #[test]
    fn lists_the_existing_notes_a_note_links_to() {
        let (_dir, mut db) = open();
        index_note(
            &mut db,
            "plan.md",
            "See [[Sync]], [[sync|again]], [[gone]] and [[a/b]].\n",
        );
        index_note(&mut db, "sync.md", "---\ntitle: Sync\n---\n");
        index_note(&mut db, "a/b.md", "---\ntitle: B\n---\n");
        let plan = VaultPath::parse("plan.md").unwrap();
        let linked: Vec<(String, String)> = db
            .linked_notes(&plan)
            .unwrap()
            .into_iter()
            .map(|note| (note.path, note.title))
            .collect();
        let expected = [("a/b.md", "B"), ("sync.md", "Sync")];
        assert_eq!(
            linked,
            expected.map(|(path, title)| (path.to_owned(), title.to_owned()))
        );
        let lone = VaultPath::parse("sync.md").unwrap();
        assert!(db.linked_notes(&lone).unwrap().is_empty());
    }

    #[test]
    fn lists_note_paths_under_a_folder_last_first() {
        let (_dir, mut db) = open();
        for path in [
            "log/2026-01.md",
            "log/2026-02.md",
            "log/old/x.md",
            "logbook.md",
            "a_b/c.md",
        ] {
            index_note(&mut db, path, "Text\n");
        }
        assert_eq!(
            db.note_paths_under("log").unwrap(),
            vec!["log/old/x.md", "log/2026-02.md", "log/2026-01.md"],
        );
        // `_` is literal, not a LIKE wildcard.
        assert!(db.note_paths_under("a-b").unwrap().is_empty());
    }

    #[test]
    fn lists_events_and_dated_tasks_in_a_date_range() {
        let (_dir, mut db) = open();
        index_note(&mut db, "before.md", "---\ndate: 2026-11-30\n---\n");
        index_note(
            &mut db,
            "trip.md",
            "---\ntitle: Trip\ndate: 2026-11-29\nend: 2026-12-01\n---\n",
        );
        index_note(
            &mut db,
            "standup.md",
            "---\ntitle: Standup\ndate: 2026-12-01\ntime: '09:00'\n---\n",
        );
        index_note(
            &mut db,
            "review.md",
            "---\ntitle: Review\ndate: 2026-12-07\n---\n",
        );
        index_note(&mut db, "after.md", "---\ndate: 2026-12-08\n---\n");
        let todo = "- [ ] Pay 📅 2026-12-07\n- [x] Book 📅 2026-12-01\n- [ ] Later 📅 2026-12-08\n";
        index_note(&mut db, "todo.md", todo);

        let events: Vec<(String, String)> = db
            .events_between("2026-12-01", "2026-12-07")
            .unwrap()
            .into_iter()
            .map(|event| (event.path, event.dates.date))
            .collect();
        let expected = [
            ("trip.md", "2026-11-29"),
            ("standup.md", "2026-12-01"),
            ("review.md", "2026-12-07"),
        ];
        assert_eq!(
            events,
            expected.map(|(path, date)| (path.to_owned(), date.to_owned()))
        );

        let tasks = db.tasks_between("2026-12-01", "2026-12-07").unwrap();
        let found: Vec<_> = tasks
            .iter()
            .map(|task| (task.task.text.as_str(), task.task.line, task.task.done))
            .collect();
        assert_eq!(found, vec![("Book", 2, true), ("Pay", 1, false)]);
        assert_eq!(tasks[0].rev_hash, RevHash::of(todo.as_bytes()));

        // A reindex without the date or tasks drops them.
        index_note(&mut db, "review.md", "---\ntitle: Review\n---\n");
        index_note(&mut db, "todo.md", "- [ ] Pay\n");
        assert_eq!(
            db.events_between("2026-12-07", "2026-12-07").unwrap(),
            vec![]
        );
        assert_eq!(
            db.tasks_between("2026-12-01", "2026-12-07").unwrap(),
            vec![]
        );
    }

    #[test]
    fn lists_overdue_tasks_oldest_first() {
        let (_dir, mut db) = open();
        index_note(
            &mut db,
            "work.md",
            "- [ ] Today 📅 2026-12-07\n- [ ] Yesterday 📅 2026-12-06\n- [x] Done 📅 2026-12-01\n",
        );
        index_note(&mut db, "alpha.md", "- [ ] Old 📅 2025-01-31\n");
        index_note(&mut db, "beta.md", "- [ ] Same day 📅 2026-12-06\n");

        let overdue: Vec<_> = db
            .overdue_tasks("2026-12-07")
            .unwrap()
            .into_iter()
            .map(|task| (task.path, task.task.text, task.task.line))
            .collect();
        let expected = [
            ("alpha.md", "Old", 1),
            ("beta.md", "Same day", 1),
            ("work.md", "Yesterday", 2),
        ];
        assert_eq!(
            overdue,
            expected.map(|(path, text, line)| (path.to_owned(), text.to_owned(), line))
        );
        assert_eq!(db.overdue_tasks("2025-01-31").unwrap(), vec![]);
        // Reads only open tasks, however many done ones history holds.
        let mut statement = db
            .conn
            .prepare(
                "EXPLAIN QUERY PLAN SELECT t.line FROM tasks t JOIN notes n ON n.id = t.note_id
                 WHERE t.done = 0 AND t.due < ?1 ORDER BY t.due, n.title, n.path, t.line",
            )
            .unwrap();
        let plan: Vec<String> = statement
            .query_map(["2026-12-07"], |row| row.get(3))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert!(
            plan.iter().any(|step| step.contains("tasks_open_by_due")),
            "{plan:?}"
        );
    }

    fn task_query(status: TaskStatus, due: DueFilter<'static>) -> TaskQuery<'static> {
        TaskQuery {
            status,
            due,
            page: None,
            tag: None,
            limit: 100,
        }
    }

    // `(path, text)` of each task `query` lists, in order.
    fn listed(db: &IndexDb, query: &TaskQuery) -> Vec<(String, String)> {
        db.tasks(query)
            .unwrap()
            .into_iter()
            .map(|listed| (listed.path, listed.task.text))
            .collect()
    }

    fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        expected
            .iter()
            .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
            .collect()
    }

    fn task_vault() -> (tempfile::TempDir, IndexDb) {
        let (dir, mut db) = open();
        index_note(
            &mut db,
            "work.md",
            "---\ntitle: Work\n---\n- [ ] Ship ⏫ 📅 2026-12-09 #Release\n- [ ] Plan #ops\n\
             - [x] Done 📅 2026-12-01 #ops\n",
        );
        index_note(
            &mut db,
            "home.md",
            "- [ ] Rent 📅 2026-12-01\n- [ ] Paint\n",
        );
        index_note(&mut db, "templates/daily.md", "- [ ] From a template\n");
        (dir, db)
    }

    #[test]
    fn lists_every_task_open_first_by_due_day_undated_last() {
        let (_dir, db) = task_vault();
        let all = listed(&db, &task_query(TaskStatus::Any, DueFilter::Any));
        assert_eq!(
            all,
            pairs(&[
                ("home.md", "Rent"),
                ("work.md", "Ship #Release"),
                ("home.md", "Paint"),
                ("work.md", "Plan #ops"),
                ("work.md", "Done #ops"),
            ])
        );
        let first = &db
            .tasks(&task_query(TaskStatus::Open, DueFilter::Any))
            .unwrap()[1];
        assert_eq!(first.title, "Work");
        assert_eq!(first.task.priority, Some(Priority::High));
        assert_eq!(first.task.tags, vec!["release"]);
        assert_eq!(first.task.line, 4);
    }

    #[test]
    fn filters_tasks_by_status() {
        let (_dir, db) = task_vault();
        let done = listed(&db, &task_query(TaskStatus::Done, DueFilter::Any));
        assert_eq!(done, pairs(&[("work.md", "Done #ops")]));
        let open = listed(&db, &task_query(TaskStatus::Open, DueFilter::Any));
        assert_eq!(open.len(), 4);
    }

    #[test]
    fn filters_tasks_by_due_day() {
        let (_dir, db) = task_vault();
        let undated = listed(&db, &task_query(TaskStatus::Any, DueFilter::None));
        assert_eq!(
            undated,
            pairs(&[("home.md", "Paint"), ("work.md", "Plan #ops")])
        );
        // Both ends inclusive, either end open.
        let within = |from, to| {
            listed(
                &db,
                &task_query(TaskStatus::Open, DueFilter::Within { from, to }),
            )
        };
        assert_eq!(
            within(Some("2026-12-01"), Some("2026-12-01")),
            pairs(&[("home.md", "Rent")])
        );
        assert_eq!(
            within(Some("2026-12-02"), None),
            pairs(&[("work.md", "Ship #Release")])
        );
        assert_eq!(within(None, Some("2026-11-30")), vec![]);
        assert_eq!(within(None, None).len(), 2);
    }

    #[test]
    fn filters_tasks_by_page_and_by_tag_in_any_case() {
        let (_dir, db) = task_vault();
        let on_page = TaskQuery {
            page: Some("home.md"),
            ..task_query(TaskStatus::Any, DueFilter::Any)
        };
        assert_eq!(
            listed(&db, &on_page),
            pairs(&[("home.md", "Rent"), ("home.md", "Paint")])
        );
        let tagged = |tag| TaskQuery {
            tag: Some(tag),
            ..task_query(TaskStatus::Any, DueFilter::Any)
        };
        assert_eq!(
            listed(&db, &tagged("OPS")),
            pairs(&[("work.md", "Plan #ops"), ("work.md", "Done #ops")])
        );
        // A whole tag only, never part of one.
        assert_eq!(listed(&db, &tagged("op")), vec![]);
    }

    #[test]
    fn a_task_list_stops_at_its_limit() {
        let (_dir, db) = task_vault();
        let query = TaskQuery {
            limit: 2,
            ..task_query(TaskStatus::Any, DueFilter::Any)
        };
        assert_eq!(db.tasks(&query).unwrap().len(), 2);
    }

    #[test]
    fn schema_change_rebuilds_the_index() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("index.db");
        let mut db = IndexDb::open(&file).unwrap();
        index_note(&mut db, "a.md", "Text\n");
        db.conn.pragma_update(None, "user_version", 0).unwrap();
        drop(db);
        assert!(IndexDb::open(&file).unwrap().stamps().unwrap().is_empty());
    }
}
