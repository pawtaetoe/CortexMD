// Deeply nested files must not crash, and nesting past the cap keeps its text.

use std::thread;

use md_codec::{parse, parse_to_json, serialize, serialize_json};
use serde::Deserialize;
use serde_json::{Value, json};

// Nesting levels the lexer opens before keeping the rest as plain text.
const CAP: usize = 100;

// The smallest stack a caller has: a secondary thread on macOS and iOS. Unoptimised code takes
// about four times as much as the app's.
const STACK: usize = match cfg!(debug_assertions) {
    true => 2 * 1024 * 1024,
    false => 512 * 1024,
};

// Runs `f` on a thread with a small stack.
fn on_small_stack(f: impl FnOnce() + Send + 'static) {
    thread::Builder::new()
        .stack_size(STACK)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

// Parsed document as JSON, read without serde_json's 128-level limit.
fn doc_json(markdown: &str) -> Value {
    let json = parse_to_json(markdown);
    let mut deserializer = serde_json::Deserializer::from_str(&json);
    deserializer.disable_recursion_limit();
    Value::deserialize(&mut deserializer).unwrap()
}

// Deepest chain of `kind` nodes nested inside each other.
fn depth_of(node: &Value, kind: &str) -> usize {
    let own = usize::from(node["type"] == kind);
    let inner = node["content"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|child| depth_of(child, kind))
        .max()
        .unwrap_or(0);
    own + inner
}

// Text nodes in document order, one per entry.
fn texts(node: &Value) -> Vec<String> {
    let mut out = Vec::new();
    collect_texts(node, &mut out);
    out
}

// The text of each source block, Markdown too much to show, in order.
fn sources(node: &Value) -> Vec<String> {
    if node["attrs"]["source"] == true {
        return texts(node);
    }
    let children = node["content"].as_array().into_iter().flatten();
    children.flat_map(sources).collect()
}

fn collect_texts(node: &Value, out: &mut Vec<String>) {
    if let Some(text) = node["text"].as_str() {
        out.push(text.to_string());
    }
    for child in node["content"].as_array().into_iter().flatten() {
        collect_texts(child, out);
    }
}

// One item per level, each indented under the one before.
fn nested_list(levels: usize, indent: usize, marker: &str) -> String {
    (0..levels)
        .map(|i| format!("{}{marker} x{i}\n", " ".repeat(indent * i)))
        .collect()
}

// Item texts `x0`, `x1`, ... in order, ignoring other text.
fn item_texts(doc: &Value) -> Vec<String> {
    texts(doc)
        .join("\n")
        .split_whitespace()
        .filter(|word| word.starts_with('x'))
        .map(str::to_string)
        .collect()
}

fn expected_items(levels: usize) -> Vec<String> {
    (0..levels).map(|i| format!("x{i}")).collect()
}

#[test]
fn quotes_at_the_cap_all_nest() {
    let doc = doc_json(&format!("{} x", ">".repeat(CAP)));
    assert_eq!(depth_of(&doc, "blockquote"), CAP);
    assert_eq!(texts(&doc), ["x"]);
}

#[test]
fn quote_past_the_cap_stays_as_text() {
    let doc = doc_json(&format!("{} x", ">".repeat(CAP + 1)));
    assert_eq!(depth_of(&doc, "blockquote"), CAP);
    assert_eq!(texts(&doc), ["> x"]);
}

#[test]
fn thousands_of_quotes_do_not_overflow() {
    on_small_stack(|| {
        let markdown = format!("{} x", ">".repeat(5000));
        let doc = doc_json(&markdown);
        assert_eq!(depth_of(&doc, "blockquote"), CAP);
        let text = texts(&doc).concat();
        assert!(text.ends_with("> x"), "{text:?}");
        assert_eq!(text.matches('>').count(), 5000 - CAP);
        let saved = serialize(&parse(&markdown));
        assert_eq!(serialize(&parse(&saved)), saved);
    });
}

#[test]
fn deep_bullet_list_keeps_every_item() {
    on_small_stack(|| {
        let doc = doc_json(&nested_list(300, 2, "-"));
        assert_eq!(depth_of(&doc, "bulletList"), CAP);
        assert_eq!(item_texts(&doc), expected_items(300));
    });
}

#[test]
fn deep_ordered_list_keeps_every_item() {
    on_small_stack(|| {
        let doc = doc_json(&nested_list(2000, 3, "1."));
        assert_eq!(depth_of(&doc, "orderedList"), CAP);
        assert_eq!(item_texts(&doc), expected_items(2000));
    });
}

#[test]
fn deep_task_list_keeps_every_item() {
    on_small_stack(|| {
        let doc = doc_json(&nested_list(150, 2, "- [ ]"));
        assert_eq!(depth_of(&doc, "taskList"), CAP);
        assert_eq!(item_texts(&doc), expected_items(150));
    });
}

#[test]
fn deep_callouts_do_not_overflow() {
    on_small_stack(|| {
        let markdown: String = (0..300)
            .map(|i| format!("{}[!NOTE] x{i}\n", "> ".repeat(i + 1)))
            .collect();
        let doc = doc_json(&markdown);
        assert!(depth_of(&doc, "callout") <= CAP);
        assert!(texts(&doc).concat().contains("x299"));
    });
}

// `levels` of emphasis, whose letters tell opening marks from closing ones.
fn nested_emphasis(levels: usize) -> String {
    (0..levels).fold("x".to_string(), |inner, level| {
        let mark = if level % 2 == 0 { '*' } else { '_' };
        format!("{mark}a {inner} a{mark}")
    })
}

#[test]
fn emphasis_past_the_cap_stays_as_text() {
    let marks = |doc: &Value| texts(doc).concat().replace(['a', ' '], "");
    assert_eq!(marks(&doc_json(&nested_emphasis(CAP))), "x");
    let markdown = nested_emphasis(CAP + 3);
    let doc = doc_json(&markdown);
    assert_eq!(marks(&doc), "*_*x*_*");
    let saved = serialize(&parse(&markdown));
    assert_eq!(texts(&doc_json(&saved)).concat(), texts(&doc).concat());
}

#[test]
fn thousands_of_emphasis_levels_do_not_overflow() {
    on_small_stack(|| {
        let markdown = nested_emphasis(5000);
        let text = texts(&doc_json(&markdown)).concat();
        assert_eq!(text.matches(['*', '_']).count(), 2 * (5000 - CAP));
        let saved = serialize(&parse(&markdown));
        assert_eq!(serialize(&parse(&saved)), saved);
    });
}

#[test]
fn list_nested_40_deep_saves() {
    let markdown = nested_list(40, 2, "-");
    let json = parse_to_json(&markdown);
    assert_eq!(serialize_json(&json).unwrap(), markdown);
}

#[test]
fn deepest_parsed_documents_save_on_a_small_stack() {
    on_small_stack(|| {
        for markdown in [format!("{} x", ">".repeat(5000)), nested_list(300, 2, "-")] {
            let expected = serialize(&parse(&markdown));
            let saved = serialize_json(&parse_to_json(&markdown)).unwrap();
            assert_eq!(saved, expected);
        }
    });
}

// Blockquotes nested `levels` deep, two JSON levels each.
fn nested_quote_json(levels: usize) -> String {
    let open = r#"{"type":"blockquote","content":["#.repeat(levels);
    let close = "]}".repeat(levels);
    format!(
        r#"{{"type":"doc","content":[{open}{{"type":"paragraph","content":[{{"type":"text","text":"x"}}]}}{close}]}}"#,
    )
}

#[test]
fn json_at_the_depth_limit_saves() {
    on_small_stack(|| {
        // Doc, paragraph and text add five levels, so 253 quotes nest 511 deep.
        let saved = serialize_json(&nested_quote_json(253)).unwrap();
        assert_eq!(saved, format!("{} x\n", vec![">"; 253].join(" ")));
    });
}

#[test]
fn json_past_the_depth_limit_is_refused() {
    on_small_stack(|| {
        // 254 quotes nest 513 deep.
        let error = serialize_json(&nested_quote_json(254)).unwrap_err();
        assert!(error.to_string().contains("deeper than 512"), "{error}");
        assert!(serialize_json(&nested_quote_json(100_000)).is_err());
    });
}

#[test]
fn brackets_inside_strings_do_not_count_as_depth() {
    let text = r#"[{\"["#.repeat(1000);
    let json = format!(
        r#"{{"type":"doc","content":[{{"type":"paragraph","content":[{{"type":"text","text":"{text}"}}]}}]}}"#,
    );
    let saved = serialize_json(&json).unwrap();
    assert_eq!(texts(&doc_json(&saved)).concat(), r#"[{"["#.repeat(1000));
}

// One line per level, from `levels` markers down to one.
fn stair(levels: usize, marker: &str) -> String {
    (1..=levels)
        .rev()
        .map(|i| format!("{}x{i}\n", marker.repeat(i)))
        .collect()
}

// Many levels of each container, alone and in each other, ending in unquoted lines where a
// reader looks for more of every level.
fn deep_texts(levels: usize) -> Vec<(&'static str, String)> {
    let lazy = |marker: &str| format!("{}x\ny\n", marker.repeat(levels));
    let quoted = |start: &str, line: &str| -> String {
        (0..levels)
            .map(|i| format!("{}{start}{line}\n", "> ".repeat(i)))
            .collect()
    };
    let details = |start: &str| {
        let open = format!("{start}<details>\n<summary>s</summary>\n\n");
        format!(
            "{}x{}\n",
            open.repeat(levels),
            "\n\n</details>".repeat(levels)
        )
    };
    let mixed_items: String = (0..levels)
        .map(|i| {
            let marker = ["- [ ]", "-", "1.", "- [x]"][i % 4];
            format!("{}{marker} x{i}\n", " ".repeat(3 * i))
        })
        .collect();
    vec![
        ("quotes", lazy("> ")),
        ("quotes, a line on each level", stair(levels, "> ")),
        ("lists in quotes", lazy("> - ")),
        ("numbers in quotes", lazy("> 1. ")),
        ("letters in quotes", lazy("> a. ")),
        ("tasks in quotes", lazy("> - [ ] ")),
        ("quotes in lists", lazy("- > ")),
        ("lists on one line", lazy("- ")),
        ("lists", nested_list(levels, 2, "-")),
        ("tasks", nested_list(levels, 2, "- [ ]")),
        ("letters", nested_list(levels, 3, "a.")),
        ("mixed items", mixed_items),
        ("toggles", details("")),
        ("callouts", quoted("> ", "[!note] x")),
        (
            "widths in quotes",
            quoted("", "<!-- column-widths: 1 -->\n|x|"),
        ),
    ]
}

// Letters and digits, less the entities that marks and empty lines are saved as.
fn letters(text: &str) -> usize {
    let text = ["&gt;", "&lt;", "&nbsp;"]
        .iter()
        .fold(text.to_string(), |text, entity| text.replace(entity, ""));
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

#[test]
fn no_nesting_overflows_or_loses_text() {
    on_small_stack(|| {
        for levels in [CAP, CAP + 1, 130] {
            for (name, markdown) in deep_texts(levels) {
                let saved = serialize_json(&parse_to_json(&markdown)).unwrap();
                assert_eq!(saved, serialize(&parse(&markdown)), "{name} {levels}");
                assert_eq!(letters(&saved), letters(&markdown), "{name} {levels}");
                assert_eq!(serialize(&parse(&saved)), saved, "{name} {levels}");
            }
        }
    });
}

// Each level was once read again for every level around it.
#[test]
fn a_line_on_each_quote_level_is_read_once() {
    let markdown = stair(CAP, "> ");
    let doc = doc_json(&markdown);
    assert_eq!(depth_of(&doc, "blockquote"), CAP);
    let lines: Vec<String> = (1..=CAP).rev().map(|i| format!("x{i}")).collect();
    assert_eq!(texts(&doc), [lines.join("\n")]);
}

#[test]
fn nesting_past_the_cap_is_a_source_block() {
    let markdown = format!("{}> x\n{}> y\n", "> ".repeat(CAP), "> ".repeat(CAP));
    let doc = doc_json(&markdown);
    assert_eq!(depth_of(&doc, "codeBlock"), 1);
    assert_eq!(texts(&doc), ["> x\n> y"]);
    assert_eq!(sources(&doc), ["> x\n> y"]);
    assert_eq!(serialize(&parse(&markdown)), markdown);
}

// Once fenced, which made a link in it code: hidden from no guest, and never put back.
#[test]
fn text_past_the_cap_is_saved_as_it_was_read() {
    on_small_stack(|| {
        for levels in [CAP + 1, 130, 300, 600] {
            for unit in ["> ", "- "] {
                let markdown = match unit {
                    "- " => (0..levels)
                        .map(|level| format!("{}- [[Plan|{level}]]\n", "  ".repeat(level)))
                        .collect(),
                    _ => format!("{}[[Plan]] `a`\n", unit.repeat(levels)),
                };
                let saved = serialize(&parse(&markdown));
                assert_eq!(saved, markdown, "{levels} {unit}");
                assert_eq!(serialize_json(&parse_to_json(&markdown)).unwrap(), markdown);
            }
        }
    });
}

// Only its depth makes Markdown a source block: fenced, the same text is code.
#[test]
fn a_source_block_and_code_of_the_same_text_stay_apart() {
    let fenced = "```\n> [[Plan]]\n```";
    let quote = "> ".repeat(CAP);
    let markdown = format!("{fenced}\n\n{quote}> [[Plan]]\n");
    let doc = doc_json(&markdown);
    assert_eq!(depth_of(&doc, "codeBlock"), 1);
    assert_eq!(sources(&doc), ["> [[Plan]]"]);
    assert_eq!(serialize(&parse(&markdown)), markdown);
}

// Where an edit may put a source block, its text is what is saved, on lines of its own.
#[test]
fn a_moved_source_block_keeps_its_text() {
    let source = json!({
        "type": "codeBlock",
        "attrs": { "language": null, "source": true },
        "content": [{ "type": "text", "text": "> [[Plan]]\n> b" }],
    });
    let text = json!({ "type": "paragraph", "content": [{ "type": "text", "text": "a" }] });
    let node = |kind: &str, content: Value| json!({ "type": kind, "content": content });
    let item = |blocks: Value| node("bulletList", json!([node("listItem", blocks)]));
    for (content, saved) in [
        (json!([source]), "> [[Plan]]\n> b\n"),
        (json!([text, source, text]), "a\n\n> [[Plan]]\n> b\n\na\n"),
        (
            json!([node("blockquote", json!([source]))]),
            "> > [[Plan]]\n> > b\n",
        ),
        (
            json!([item(json!([text, source, text]))]),
            "- a\n  > [[Plan]]\n  > b\n\n  a\n",
        ),
    ] {
        let markdown = serialize_json(&node("doc", content).to_string()).unwrap();
        assert_eq!(markdown, saved);
        assert_eq!(serialize(&parse(&markdown)), markdown);
    }
}

// Out of the containers that kept it from starting a line, a comment block's marker would make
// the text after it the page's comments.
#[test]
fn a_moved_source_block_makes_no_comment_block() {
    let review = "<!-- cortex-review:start -->\n### [c1] x\n<!-- cortex-review:end -->";
    let source = |text: String| {
        json!({
            "type": "codeBlock",
            "attrs": { "language": null, "source": true },
            "content": [{ "type": "text", "text": text }],
        })
    };
    let quoted = json!({ "type": "blockquote", "content": [source(format!("> a\n\n{review}"))] });
    for (block, saved) in [
        (source(review.to_owned()), format!(" {review}\n")),
        (
            source(format!("> a\n\n{review}")),
            format!("> a\n\n {review}\n"),
        ),
        (
            quoted,
            format!("> > a\n>\n> {}\n", review.replace('\n', "\n> ")),
        ),
    ] {
        let doc = json!({ "type": "doc", "content": [block] });
        assert_eq!(serialize_json(&doc.to_string()).unwrap(), saved);
    }
}
