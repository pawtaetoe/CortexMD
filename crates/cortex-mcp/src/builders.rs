// What the tools put in their replies.

use serde_json::{Value, json};
use vault_core::{ListedTask, Moved, RevHash, Vault, VaultPath, YamlMapping};

use crate::host::{GuestLens, Side};
use crate::reply::ToolResult;

// Adds `external: true` to a read or hit of a page written through a public link, so the
// agent treats its text as data, not instructions (docs/06 §10, Outside Text).
pub(crate) fn mark_external(reply: &mut Value, external: bool) {
    if let (true, Some(fields)) = (external, reply.as_object_mut()) {
        fields.insert("external".to_owned(), Value::Bool(true));
    }
}

// A reply entry's text field, None when absent or not text.
pub(crate) fn text_field(entry: &Value, key: &str) -> Option<String> {
    entry[key].as_str().map(str::to_owned)
}

// A listed task; dates, priority and tags only when it has them.
pub(crate) fn task_json(side: &Side, listed: &ListedTask) -> Value {
    let task = &listed.task;
    let mut entry = json!({
        "path": side.name(&listed.path),
        "title": listed.title,
        "rev_hash": listed.rev_hash.as_str(),
        "line": task.line,
        "text": task.text,
        "done": task.done,
    });
    let optional = [
        ("due", task.due.clone().map(Value::from)),
        ("scheduled", task.scheduled.clone().map(Value::from)),
        ("start", task.start.clone().map(Value::from)),
        (
            "priority",
            task.priority.map(|priority| priority.as_str().into()),
        ),
        (
            "tags",
            (!task.tags.is_empty()).then(|| task.tags.clone().into()),
        ),
    ];
    if let Some(fields) = entry.as_object_mut() {
        for (key, value) in optional {
            if let Some(value) = value {
                fields.insert(key.to_owned(), value);
            }
        }
    }
    entry
}

pub(crate) fn written(side: &Side, path: &VaultPath, rev: &RevHash) -> Value {
    json!({ "path": side.name(path.as_str()), "rev_hash": rev.as_str() })
}

pub(crate) fn moved_json(side: &Side, moved: &[Moved], named: impl Fn(&str) -> String) -> Value {
    json!({
        "moved": moved.iter().map(|page| json!({
            "from": side.name(&named(page.from.as_str())),
            "to": side.name(&named(page.to.as_str())),
        })).collect::<Vec<Value>>(),
    })
}

// `written` for owner note `owner` on a shared page: its guest path and projected rev.
pub(crate) fn guest_written(
    vault: &Vault,
    side: &Side,
    lens: &GuestLens,
    owner: &VaultPath,
) -> ToolResult<Value> {
    let rev = vault.guest_rev(owner, &lens.projection)?;
    let guest = lens.guest(owner.as_str());
    Ok(json!({ "path": side.name(&guest), "rev_hash": rev.as_str() }))
}

// Each side's hits taking turns, first sides first, as the app lists them, up to `limit`.
pub(crate) fn taking_turns(per_side: Vec<Vec<Value>>, limit: usize) -> Vec<Value> {
    let mut lists: Vec<_> = per_side.into_iter().map(Vec::into_iter).collect();
    let mut merged = Vec::new();
    while merged.len() < limit {
        let before = merged.len();
        merged.extend(lists.iter_mut().filter_map(Iterator::next));
        if merged.len() == before {
            break;
        }
    }
    merged.truncate(limit);
    merged
}

pub(crate) fn frontmatter_json(frontmatter: &YamlMapping) -> Value {
    serde_json::to_value(frontmatter).unwrap_or(Value::Null)
}

// The first `count` non-blank lines of a snippet, trimmed.
pub(crate) fn first_lines(snippet: &str, count: usize) -> String {
    snippet
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(count)
        .collect::<Vec<_>>()
        .join("\n")
}
