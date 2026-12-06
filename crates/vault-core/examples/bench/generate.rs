// Seeded generator of a realistic vault for the benchmark (docs/05 §6).
use std::fs;
use std::io;
use std::path::Path;

// Pages at the vault root, per thousand; every other page nests under an earlier one.
const TOP_LEVEL_PER_MILLE: usize = 10;
// Deepest nesting, the root level counting as 1.
const MAX_DEPTH: usize = 5;
const CJK_PERCENT: u64 = 15;
const MAX_LINKS: usize = 6;
const MIN_BLOCKS: usize = 3;
const MAX_BLOCKS: usize = 12;

const WORDS: &[&str] = &[
    "sync",
    "merge",
    "conflict",
    "database",
    "index",
    "meeting",
    "notes",
    "backlinks",
    "keyboard",
    "shortcut",
    "release",
    "project",
    "roadmap",
    "editor",
    "sidebar",
    "search",
    "vault",
    "history",
    "budget",
    "review",
    "agent",
    "server",
    "client",
    "device",
    "folder",
    "page",
    "table",
    "callout",
    "toggle",
    "heading",
    "paragraph",
    "attachment",
    "preview",
    "render",
    "latency",
    "startup",
    "cache",
    "journal",
    "commit",
    "rollback",
    "backup",
    "restore",
    "token",
    "policy",
    "schema",
    "migration",
    "query",
    "ranking",
    "snippet",
    "trigram",
    "stemming",
    "focus",
    "caret",
    "selection",
    "clipboard",
    "drag",
    "drop",
    "layout",
    "theme",
    "font",
    "spacing",
    "motion",
    "palette",
    "command",
    "plan",
    "design",
    "draft",
    "outline",
    "summary",
    "decision",
    "constraint",
    "question",
    "answer",
    "idea",
    "reading",
    "article",
    "book",
    "chapter",
    "quote",
    "recipe",
    "travel",
    "garden",
    "pantry",
    "invoice",
    "contract",
    "hiring",
    "interview",
    "feedback",
    "retro",
    "sprint",
    "milestone",
    "deadline",
    "weekly",
    "monthly",
    "quarter",
    "goal",
    "habit",
    "health",
    "exercise",
    "sleep",
    "coffee",
    "music",
    "photo",
    "camera",
    "lens",
    "map",
    "city",
    "river",
    "mountain",
    "winter",
    "summer",
    "morning",
    "evening",
    "kernel",
    "compiler",
    "parser",
    "network",
    "protocol",
];
const TAGS: &[&str] = &[
    "project",
    "meeting",
    "idea",
    "reference",
    "journal",
    "research",
    "todo",
    "reading",
];
const STATUSES: &[&str] = &["draft", "active", "done", "archived"];
const ICONS: &[&str] = &["📄", "📌", "🧪", "📚", "🗂️", "💡"];
// Chinese, Japanese and Korean phrases for CJK pages; search queries reuse them.
pub const CJK_PHRASES: &[&str] = &[
    "知识管理",
    "数据库索引",
    "会议记录",
    "同步冲突",
    "版本历史",
    "检索结果",
    "プロジェクト計画",
    "検索エンジン",
    "週次レビュー",
    "読書メモ",
    "회의록",
    "데이터베이스",
    "주간 계획",
    "여행 일정",
];
const CODE: &str = "```rust\nfn total(items: &[u32]) -> u32 {\n    items.iter().sum()\n}\n```";

// A generated vault's notes, in creation order.
// - `paths`: each note's vault path.
// - `inbound`: how many other notes link to each.
pub struct Generated {
    pub paths: Vec<String>,
    pub inbound: Vec<usize>,
}

// Writes `count` notes under `root`; the same seed always gives the same bytes.
pub fn generate(root: &Path, count: usize, seed: u64) -> io::Result<Generated> {
    let mut rng = Rng(seed);
    let top_level = (count * TOP_LEVEL_PER_MILLE / 1000).max(1);
    let mut paths: Vec<String> = Vec::with_capacity(count);
    let mut depths = Vec::with_capacity(count);
    for index in 0..count {
        let slug = format!("{}-{}-{index}", rng.pick(WORDS), rng.pick(WORDS));
        if index < top_level {
            paths.push(format!("{slug}.md"));
            depths.push(1);
            continue;
        }
        // Uniform over earlier pages, so early ones grow into busy areas.
        let parent = loop {
            let candidate = rng.below(index);
            if depths[candidate] < MAX_DEPTH {
                break candidate;
            }
        };
        let folder = paths[parent].strip_suffix(".md").unwrap_or(&paths[parent]);
        paths.push(format!("{folder}/{slug}.md"));
        depths.push(depths[parent] + 1);
    }

    let mut inbound = vec![0; count];
    for (index, path) in paths.iter().enumerate() {
        let targets = link_targets(&mut rng, count, index);
        for &target in &targets {
            inbound[target] += 1;
        }
        let links: Vec<&str> = targets
            .iter()
            .map(|&target| paths[target].strip_suffix(".md").unwrap_or(&paths[target]))
            .collect();
        let file = root.join(path);
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(file, note_text(&mut rng, &links))?;
    }
    Ok(Generated { paths, inbound })
}

// Distinct notes `from` links to, never itself.
fn link_targets(rng: &mut Rng, count: usize, from: usize) -> Vec<usize> {
    let mut targets = Vec::new();
    for _ in 0..rng.below(MAX_LINKS + 1) {
        // Squaring skews links toward early pages, so a few become hubs.
        let unit = rng.unit();
        let target = (unit * unit * count as f64) as usize;
        if target != from && !targets.contains(&target) {
            targets.push(target);
        }
    }
    targets
}

fn note_text(rng: &mut Rng, links: &[&str]) -> String {
    let cjk = rng.chance(CJK_PERCENT);
    let title = if cjk {
        format!("{} {}", rng.pick(CJK_PHRASES), rng.pick(CJK_PHRASES))
    } else {
        capitalize(&words(rng, 2, 4))
    };
    let mut text = format!(
        "---\ntitle: {title}\ntags: [{}, {}]\n",
        rng.pick(TAGS),
        rng.pick(TAGS),
    );
    if rng.chance(30) {
        text.push_str(&format!("status: {}\n", rng.pick(STATUSES)));
    }
    if rng.chance(10) {
        text.push_str(&format!("icon: {}\n", rng.pick(ICONS)));
    }
    text.push_str("---\n");

    let mut pending = links.iter();
    let mut blocks = Vec::new();
    for _ in 0..MIN_BLOCKS + rng.below(MAX_BLOCKS - MIN_BLOCKS + 1) {
        let block = match rng.below(10) {
            0 => format!("## {}", capitalize(&words(rng, 1, 3))),
            1 => list(rng, "- "),
            2 => list(rng, "- [ ] "),
            3 => CODE.to_owned(),
            4 => format!("> {}", sentence(rng)),
            _ if cjk => format!("{}{}", cjk_sentence(rng), cjk_sentence(rng)),
            _ => {
                let mut paragraph = (0..2 + rng.below(3))
                    .map(|_| sentence(rng))
                    .collect::<Vec<_>>();
                if let Some(link) = pending.next() {
                    paragraph.push(format!("See [[{link}]] for more."));
                }
                paragraph.join(" ")
            }
        };
        blocks.push(block);
    }
    let rest: Vec<String> = pending.map(|link| format!("- [[{link}]]")).collect();
    if !rest.is_empty() {
        blocks.push(format!("## Related\n\n{}", rest.join("\n")));
    }
    text.push_str(&blocks.join("\n\n"));
    text.push('\n');
    text
}

fn words(rng: &mut Rng, min: usize, max: usize) -> String {
    let count = min + rng.below(max - min + 1);
    (0..count)
        .map(|_| *rng.pick(WORDS))
        .collect::<Vec<_>>()
        .join(" ")
}

fn sentence(rng: &mut Rng) -> String {
    format!("{}.", capitalize(&words(rng, 6, 14)))
}

fn cjk_sentence(rng: &mut Rng) -> String {
    format!(
        "{}的{}和{}。",
        rng.pick(CJK_PHRASES),
        rng.pick(CJK_PHRASES),
        rng.pick(WORDS)
    )
}

fn list(rng: &mut Rng, marker: &str) -> String {
    (0..2 + rng.below(4))
        .map(|_| format!("{marker}{}", capitalize(&words(rng, 2, 6))))
        .collect::<Vec<_>>()
        .join("\n")
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

// SplitMix64: tiny, and stable across Rust and crate versions.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    // Uniform in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}
