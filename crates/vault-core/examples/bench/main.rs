// Vault benchmark against the docs/05 §6 budgets, on a generated 10,000-note vault.
// Run: `cargo run -p vault-core --release --example bench`. Exits 1 when a result is over
// budget; `BENCH_BUDGET_FACTOR` scales every budget (CI uses 3 on noisy shared runners).
mod generate;

use std::env;
use std::error::Error;
use std::fs;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use generate::{CJK_PHRASES, generate};
use vault_core::{FOLDER_VIEW_LIMIT, TextExtractor, Vault, VaultPath};

const NOTES: usize = 10_000;
const SEED: u64 = 0x5EED_C0DE;
// As the app's search command.
const SEARCH_LIMIT: usize = 50;
const SEARCH_ROUNDS: usize = 20;
const LINKED_FROM_ROUNDS: usize = 5;
const FOLDER_VIEW_ROUNDS: usize = 20;
// Most-linked pages, plus as many from the rest, for Linked from and Mentioned in.
const LINKED_FROM_PAGES: usize = 20;
// As the app's Mentioned in list.
const MENTION_PAGES: usize = 20;
// Pages named by a word thousands of others use, Mentioned in's worst case.
const COMMON_NAMES: &[&str] = &["Sync", "Journal", "Search", "Release plan"];
// As typed into the palette: words, phrases, prefixes, a miss, and CJK (trigram and title).
const QUERIES: &[&str] = &[
    "s",
    "pro",
    "sync",
    "merge conflict",
    "database index",
    "meeting notes",
    "keyboard shortcut",
    "release plan",
    "backlinks",
    "the",
    "zzzz",
    "会议",
    "회의록",
    "検索エンジン",
];

const INDEX_BUILD_BUDGET: Duration = Duration::from_secs(60);
const STARTUP_SCAN_BUDGET: Duration = Duration::from_secs(2);
const SEARCH_P95_BUDGET: Duration = Duration::from_millis(50);

// One table row; `budget` is `None` for results §6 sets no budget for.
struct Row {
    measure: String,
    result: Duration,
    budget: Option<Duration>,
}

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let factor = budget_factor()?;
    let dir = tempfile::tempdir()?;
    // Only read-only vaults keep an index there.
    let cache = tempfile::tempdir()?;
    eprintln!("Generating {NOTES} notes in {}…", dir.path().display());
    let generated = generate(dir.path(), NOTES, SEED)?;
    let mut common = Vec::new();
    for name in COMMON_NAMES {
        let path = format!("{}.md", name.to_lowercase().replace(' ', "-"));
        fs::write(dir.path().join(&path), format!("# {name}\n"))?;
        common.push(VaultPath::parse(&path)?);
    }

    // Fresh `.cortex/`: every note is read and indexed. Files sit in the OS cache.
    let started = Instant::now();
    let vault = Vault::open_with(dir.path(), TextExtractor::Disabled, cache.path())?;
    let cold = started.elapsed();
    drop(vault);
    let started = Instant::now();
    let vault = Vault::open_with(dir.path(), TextExtractor::Disabled, cache.path())?;
    let warm = started.elapsed();

    let queries: Vec<&str> = QUERIES
        .iter()
        .copied()
        .chain(CJK_PHRASES.iter().copied())
        .collect();
    let mut search = Vec::new();
    for _ in 0..SEARCH_ROUNDS {
        for query in &queries {
            let started = Instant::now();
            vault.search(query, SEARCH_LIMIT)?;
            search.push(started.elapsed());
        }
    }

    let mut by_inbound: Vec<usize> = (0..NOTES).collect();
    by_inbound.sort_by_key(|&index| std::cmp::Reverse(generated.inbound[index]));
    let hubs = &by_inbound[..LINKED_FROM_PAGES];
    let others = by_inbound.iter().rev().step_by(NOTES / LINKED_FROM_PAGES);
    let pages: Vec<VaultPath> = hubs
        .iter()
        .chain(others)
        .map(|&index| VaultPath::parse(&generated.paths[index]))
        .collect::<Result<_, _>>()?;
    let mut linked_from = Vec::new();
    for _ in 0..LINKED_FROM_ROUNDS {
        for page in &pages {
            let started = Instant::now();
            vault.linked_from(page)?;
            linked_from.push(started.elapsed());
        }
    }
    let mut mentions = Vec::new();
    let mut most_mentioned = 0;
    for _ in 0..LINKED_FROM_ROUNDS {
        for page in pages.iter().chain(&common) {
            let started = Instant::now();
            let listed = vault.unlinked_mentions(page, 0, MENTION_PAGES)?;
            mentions.push(started.elapsed());
            most_mentioned = most_mentioned.max(listed.pages.len());
        }
    }
    search.sort();
    linked_from.sort();
    mentions.sort();
    let folder_view = time_folder_view()?;

    let rows = [
        Row {
            measure: format!("Full index rebuild, {NOTES} notes"),
            result: cold,
            budget: Some(INDEX_BUILD_BUDGET),
        },
        Row {
            measure: "Startup scan, warm cache".to_owned(),
            result: warm,
            budget: Some(STARTUP_SCAN_BUDGET),
        },
        Row {
            measure: "Search p50 (info)".to_owned(),
            result: percentile(&search, 50),
            budget: None,
        },
        Row {
            measure: "Search p95".to_owned(),
            result: percentile(&search, 95),
            budget: Some(SEARCH_P95_BUDGET),
        },
        Row {
            measure: "Linked from p50 (info)".to_owned(),
            result: percentile(&linked_from, 50),
            budget: None,
        },
        Row {
            measure: "Linked from p95 (info)".to_owned(),
            result: percentile(&linked_from, 95),
            budget: None,
        },
        Row {
            measure: "Mentioned in p50 (info)".to_owned(),
            result: percentile(&mentions, 50),
            budget: None,
        },
        Row {
            measure: format!("Mentioned in, {MENTION_PAGES} pages, p95"),
            result: percentile(&mentions, 95),
            budget: Some(SEARCH_P95_BUDGET),
        },
        Row {
            measure: format!("Folder view, {FOLDER_VIEW_LIMIT} pages, p95 (info)"),
            result: percentile(&folder_view, 95),
            budget: None,
        },
    ];
    let over = print_table(&rows, factor);
    println!(
        "{} searches over {} queries, {} Linked from lookups; most-linked page has {} links in.",
        search.len(),
        queries.len(),
        linked_from.len(),
        generated.inbound[hubs[0]],
    );
    println!(
        "{} Mentioned in lookups; the fullest listed {most_mentioned} pages.",
        mentions.len(),
    );
    Ok(if over {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

// Sorted times to list a page's sub-pages for its Table and Kanban views, in a vault of one
// page holding as many as a view shows, each with a title, a status and tags.
fn time_folder_view() -> Result<Vec<Duration>, Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let statuses = ["active", "review", "backlog", "done", "archived"];
    fs::write(dir.path().join("board.md"), "# Board\n")?;
    fs::create_dir(dir.path().join("board"))?;
    for index in 0..FOLDER_VIEW_LIMIT {
        let status = statuses[index % statuses.len()];
        let text = format!(
            "---\ntitle: Card {index}\nstatus: {status}\ntags: [bench, t{}]\n---\nBody\n",
            index % 7
        );
        fs::write(dir.path().join(format!("board/card-{index}.md")), text)?;
    }
    let vault = Vault::open_with(dir.path(), TextExtractor::Disabled, cache.path())?;
    let board = VaultPath::parse("board.md")?;
    let mut times = Vec::new();
    for _ in 0..FOLDER_VIEW_ROUNDS {
        let started = Instant::now();
        let listed = vault.sub_pages(&board)?;
        times.push(started.elapsed());
        assert_eq!(listed.notes.len(), FOLDER_VIEW_LIMIT);
    }
    times.sort();
    Ok(times)
}

// Scale for every budget, from `BENCH_BUDGET_FACTOR`; 1 when unset.
fn budget_factor() -> Result<f64, Box<dyn Error>> {
    let Ok(value) = env::var("BENCH_BUDGET_FACTOR") else {
        return Ok(1.0);
    };
    match value.parse::<f64>() {
        Ok(factor) if factor.is_finite() && factor >= 1.0 => Ok(factor),
        _ => {
            Err(format!("BENCH_BUDGET_FACTOR must be a number of at least 1, not {value:?}").into())
        }
    }
}

// Nearest-rank percentile of sorted samples.
fn percentile(sorted: &[Duration], percent: usize) -> Duration {
    let rank = (sorted.len() * percent).div_ceil(100);
    sorted[rank.max(1) - 1]
}

// Prints the table; true when any result is over its scaled budget.
fn print_table(rows: &[Row], factor: f64) -> bool {
    if factor != 1.0 {
        println!("Budgets scaled by {factor}×.");
    }
    println!(
        "{:<36} {:>10} {:>10}  Status",
        "Measure", "Result", "Budget"
    );
    let mut over = false;
    for row in rows {
        let (budget, status) = match row.budget {
            Some(budget) => {
                let limit = budget.mul_f64(factor);
                over |= row.result > limit;
                let status = if row.result > limit { "OVER" } else { "ok" };
                (format!("< {}", show(limit)), status)
            }
            None => ("—".to_owned(), ""),
        };
        println!(
            "{:<36} {:>10} {:>10}  {status}",
            row.measure,
            show(row.result),
            budget
        );
    }
    over
}

fn show(duration: Duration) -> String {
    if duration >= Duration::from_secs(1) {
        format!("{:.2} s", duration.as_secs_f64())
    } else {
        format!("{:.1} ms", duration.as_secs_f64() * 1000.0)
    }
}
