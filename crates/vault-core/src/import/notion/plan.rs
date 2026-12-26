// Every imported page and where it goes, worked out before anything is written, so links
// resolve to pages not yet written (docs/03 §6, Atomicity & Resume). Planning reads only the
// export, so the same zip always gives the same paths.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_norway::Mapping;

use super::archive::Archive;
use super::csv::Table;
use super::markdown::{full_title, property_values};
use super::rows::{Entry, Values, match_rows};
use crate::error::{Result, VaultError};
use crate::notes::path::{MAX_PATH_CHARS, VaultPath, fold, portable_stem};
use crate::vault::slugify;

// Hex digits of a Notion page id, as export file names end with it.
const ID_LEN: usize = 32;
const UNTITLED: &str = "Untitled";
const UNTITLED_DATABASE: &str = "Untitled Database";
// Hex digits on each side of a shortened id, as in `abcd-wxyz`.
const SHORT_ID_HALF: usize = 4;
// Room kept in a path for a `-NNN` slug suffix and `.md`.
const SUFFIX_ROOM: usize = 4 + 3;
// The shortest slug a page is given; with less room left it is too deeply nested.
const MIN_SLUG_CHARS: usize = 8;

pub(crate) struct Node {
    pub(crate) title: String,
    // The page's Markdown file in the export; None for a database with no page of its own, or a
    // row with no page file.
    pub(crate) md: Option<String>,
    pub(crate) is_database: bool,
    // A database row's CSV values, typed, and as its repeated property lines show them.
    pub(crate) properties: Mapping,
    pub(crate) cells: Values,
    pub(crate) parent: Option<usize>,
    pub(crate) children: Vec<usize>,
    // None when the page is nested too deeply for a vault path.
    pub(crate) path: Option<VaultPath>,
}

impl Node {
    // The vault path without `.md`, as `[[...]]` links name it.
    pub(crate) fn slug(&self) -> Option<&str> {
        self.path.as_ref().map(|path| {
            let path = path.as_str();
            path.strip_suffix(".md").unwrap_or(path)
        })
    }
}

pub(crate) struct Plan {
    pub(crate) nodes: Vec<Node>,
    pub(crate) roots: Vec<usize>,
    by_id: HashMap<String, usize>,
    by_entry: HashMap<String, usize>,
}

// What one export stem (a file name without `.md` or `.csv`) holds.
#[derive(Default)]
struct Stem {
    md: Option<String>,
    csv: Option<String>,
    all_csv: Option<String>,
}

impl Plan {
    // The pages of the export as a tree, without paths yet; refused when it has none.
    pub(crate) fn build(archive: &mut Archive) -> Result<Self> {
        let stems = stems(archive.names());
        if stems.is_empty() {
            return Err(VaultError::ImportRefused(
                "This zip has no Notion pages in it. In Notion, export as Markdown & CSV, then choose the zip it gives you.".to_owned(),
            ));
        }
        let mut plan = Self {
            nodes: Vec::new(),
            roots: Vec::new(),
            by_id: HashMap::new(),
            by_entry: HashMap::new(),
        };
        let mut folders = Folders::default();
        for (stem, files) in &stems {
            let (title, id) = split_id(last_segment(stem));
            let index = plan.nodes.len();
            let is_database = files.csv.is_some() || files.all_csv.is_some();
            let file_title = title_or_untitled(title);
            let full = match &files.md {
                Some(md) => full_title(&String::from_utf8_lossy(&archive.read(md)?), &file_title),
                None => file_title,
            };
            plan.nodes.push(Node {
                title: full,
                md: files.md.clone(),
                is_database,
                properties: Mapping::new(),
                cells: Values::new(),
                parent: None,
                children: Vec::new(),
                path: None,
            });
            folders.by_stem.insert(stem.as_str(), index);
            folders
                .by_title
                .entry((parent_dir(stem), title))
                .or_default()
                .push(Named {
                    index,
                    id: id.clone(),
                    is_database,
                });
            if let Some(id) = id {
                plan.by_id.entry(id).or_insert(index);
            }
            for entry in [&files.md, &files.csv, &files.all_csv]
                .into_iter()
                .flatten()
            {
                plan.by_entry.insert(entry.clone(), index);
            }
        }
        for (&stem, &index) in &folders.by_stem {
            plan.nodes[index].parent = folders.owner(parent_dir(stem));
        }
        // Children by stem, so siblings keep the export's order.
        let ordered: Vec<usize> = stems
            .keys()
            .map(|stem| folders.by_stem[stem.as_str()])
            .collect();
        for &index in &ordered {
            match plan.nodes[index].parent {
                Some(parent) => plan.nodes[parent].children.push(index),
                None => plan.roots.push(index),
            }
        }
        for (stem, files) in &stems {
            if let Some(csv) = files.all_csv.as_ref().or(files.csv.as_ref()) {
                let text = String::from_utf8_lossy(&archive.read(csv)?).into_owned();
                plan.add_rows(archive, folders.by_stem[stem.as_str()], Table::parse(&text))?;
            }
        }
        Ok(plan)
    }

    // Matches the CSV's rows to the database's row pages; a row without a page becomes one.
    fn add_rows(&mut self, archive: &mut Archive, database: usize, table: Table) -> Result<()> {
        let children = self.nodes[database].children.clone();
        let mut shown = Vec::with_capacity(children.len());
        for &child in &children {
            let text = match &self.nodes[child].md {
                Some(md) => archive.read(md)?,
                None => Vec::new(),
            };
            shown.push(property_values(
                &String::from_utf8_lossy(&text),
                &table.columns,
            ));
        }
        let titles: Vec<String> = table
            .rows
            .iter()
            .map(|row| title_or_untitled(&row.title))
            .collect();
        let rows: Vec<Entry> = titles
            .iter()
            .zip(&table.rows)
            .map(|(title, row)| (title.as_str(), &row.cells))
            .collect();
        let pages: Vec<Entry> = children
            .iter()
            .zip(&shown)
            .map(|(&child, values)| (self.nodes[child].title.as_str(), values))
            .collect();
        let matched = match_rows(&rows, &pages);
        for ((row, title), found) in table.rows.into_iter().zip(titles).zip(matched) {
            let index = match found {
                Some(page) => children[page],
                None => {
                    let index = self.nodes.len();
                    self.nodes.push(Node {
                        title,
                        md: None,
                        is_database: false,
                        properties: Mapping::new(),
                        cells: Values::new(),
                        parent: Some(database),
                        children: Vec::new(),
                        path: None,
                    });
                    self.nodes[database].children.push(index);
                    index
                }
            };
            self.nodes[index].properties = row.properties;
            self.nodes[index].cells = row.cells;
        }
        Ok(())
    }

    // Gives every page its path under `folder`, the import page's sub-page folder: a slug of
    // its title, numbered on collisions among siblings, inside its parent's folder.
    pub(crate) fn place(&mut self, folder: &str) {
        let roots = self.roots.clone();
        self.place_children(folder, &roots);
    }

    fn place_children(&mut self, folder: &str, children: &[usize]) {
        let mut used = HashSet::new();
        for &child in children {
            let path = free_path(folder, &self.nodes[child].title, &mut used);
            let below = path
                .as_ref()
                .map(|path| path.as_str().trim_end_matches(".md").to_owned());
            self.nodes[child].path = path;
            let grandchildren = self.nodes[child].children.clone();
            match below {
                Some(below) => self.place_children(&below, &grandchildren),
                None => self.leave_out(&grandchildren),
            }
        }
    }

    fn leave_out(&mut self, children: &[usize]) {
        for &child in children {
            self.nodes[child].path = None;
            let grandchildren = self.nodes[child].children.clone();
            self.leave_out(&grandchildren);
        }
    }

    // The page a link targets: by the last Notion id in `target` (decoded), else by `entry`,
    // the file it names in the export.
    pub(crate) fn linked(&self, target: &str, entry: &str) -> Option<usize> {
        match last_id(target) {
            Some(id) => self.by_id.get(&id).copied(),
            None => self.by_entry.get(entry).copied(),
        }
    }
}

// Export stems in name order, from each page's `.md` and each database's `.csv` and
// `_all.csv`.
fn stems<'a>(names: impl Iterator<Item = &'a str>) -> BTreeMap<String, Stem> {
    let mut stems: BTreeMap<String, Stem> = BTreeMap::new();
    for name in names {
        let lower = name.to_lowercase();
        if lower.ends_with(".md") {
            let stem = &name[..name.len() - ".md".len()];
            stems.entry(stem.to_owned()).or_default().md = Some(name.to_owned());
        } else if lower.ends_with("_all.csv") {
            let stem = &name[..name.len() - "_all.csv".len()];
            stems.entry(stem.to_owned()).or_default().all_csv = Some(name.to_owned());
        } else if lower.ends_with(".csv") {
            let stem = &name[..name.len() - ".csv".len()];
            stems.entry(stem.to_owned()).or_default().csv = Some(name.to_owned());
        }
    }
    stems
}

// A stem as its folder and title find it.
struct Named {
    index: usize,
    id: Option<String>,
    is_database: bool,
}

// Each stem's node, by its whole stem and by its folder and title, to find the page a
// sub-page folder belongs to.
#[derive(Default)]
struct Folders<'a> {
    by_stem: HashMap<&'a str, usize>,
    by_title: HashMap<(&'a str, &'a str), Vec<Named>>,
}

impl Folders<'_> {
    // The page or database whose folder holds `dir`, nearest first; None at the top.
    fn owner(&self, mut dir: &str) -> Option<usize> {
        while !dir.is_empty() {
            if let Some(index) = self.named(dir) {
                return Some(index);
            }
            dir = parent_dir(dir);
        }
        None
    }

    // The stem the folder `dir` is named after. Newer exports name it:
    // - `Title <id>`, the whole stem, as older ones do;
    // - `Title`, when no sibling shares the title;
    // - `Title abcd-wxyz`, the id's first and last 4 digits, when one does;
    // - `Untitled`, for an `Untitled Database`.
    fn named(&self, dir: &str) -> Option<usize> {
        if let Some(&index) = self.by_stem.get(dir) {
            return Some(index);
        }
        let folder = parent_dir(dir);
        let name = last_segment(dir);
        let titled = |title| self.by_title.get(&(folder, title)).into_iter().flatten();
        if let Some(named) = titled(name).next() {
            return Some(named.index);
        }
        if let Some((title, head, tail)) = short_id(name) {
            let matched = titled(title).find(|named| {
                named
                    .id
                    .as_ref()
                    .is_some_and(|id| id.starts_with(&head) && id.ends_with(&tail))
            });
            if let Some(named) = matched {
                return Some(named.index);
            }
        }
        if name == UNTITLED {
            return titled(UNTITLED_DATABASE)
                .find(|named| named.is_database)
                .map(|named| named.index);
        }
        None
    }
}

// `Title abcd-wxyz` as the title and the two halves, lowercased.
fn short_id(name: &str) -> Option<(&str, String, String)> {
    let (title, suffix) = name.rsplit_once(' ')?;
    let (head, tail) = suffix.split_once('-')?;
    let is_half = |half: &str| {
        half.len() == SHORT_ID_HALF && half.bytes().all(|byte| byte.is_ascii_hexdigit())
    };
    (is_half(head) && is_half(tail))
        .then(|| (title.trim(), head.to_lowercase(), tail.to_lowercase()))
}

pub(crate) fn parent_dir(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn last_segment(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

// `Title <32-hex-id>` as the title and the id, lowercased.
pub(crate) fn split_id(name: &str) -> (&str, Option<String>) {
    match name.rsplit_once(' ') {
        Some((title, id)) if is_id(id) => (title.trim(), Some(id.to_lowercase())),
        _ => (name.trim(), None),
    }
}

fn is_id(text: &str) -> bool {
    text.len() == ID_LEN && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

// The last run of exactly 32 hex digits in `text`, lowercased.
fn last_id(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut end = bytes.len();
    let mut found = None;
    while end > 0 {
        if !bytes[end - 1].is_ascii_hexdigit() {
            end -= 1;
            continue;
        }
        let mut start = end;
        while start > 0 && bytes[start - 1].is_ascii_hexdigit() {
            start -= 1;
        }
        if end - start == ID_LEN {
            found = Some(text[start..end].to_lowercase());
            break;
        }
        end = start;
    }
    found
}

fn title_or_untitled(title: &str) -> String {
    match title.trim() {
        "" => UNTITLED.to_owned(),
        title => title.to_owned(),
    }
}

// `<folder>/<slug>.md` for `title`, numbered past the names in `used` (folded, as a
// case-insensitive drive would see them), the slug shortened to fit the path limit. None when
// the folder leaves too little room.
fn free_path(folder: &str, title: &str, used: &mut HashSet<String>) -> Option<VaultPath> {
    let room = MAX_PATH_CHARS.checked_sub(folder.chars().count() + 1 + SUFFIX_ROOM)?;
    if room < MIN_SLUG_CHARS {
        return None;
    }
    let slug = slugify(title);
    let base: String = slug.chars().take(room).collect();
    // A name Windows reserves, such as `con`, gets a `_`.
    let base = portable_stem(base.trim_end_matches('-'), room);
    let mut attempt = 1;
    loop {
        let name = match attempt {
            1 => base.clone(),
            n => format!("{base}-{n}"),
        };
        if used.insert(fold(&name)) {
            return VaultPath::parse(&format!("{folder}/{name}.md")).ok();
        }
        attempt += 1;
    }
}
