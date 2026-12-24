// The literal cases of `src/editor/__tests__/markdownCodec.test.js`.

use md_codec::{Document, Node, NodeKind, parse, serialize};
use serde_json::{Value, json};

fn round_trip(markdown: &str) -> String {
    serialize(&parse(markdown))
}

fn to_json(doc: &Document) -> Value {
    serde_json::to_value(doc).expect("document JSON")
}

// Node types depth-first, as the JS test's `types` helper lists them.
fn types(value: &Value) -> Vec<String> {
    let mut out = vec![value["type"].as_str().unwrap_or_default().to_string()];
    for child in value["content"].as_array().into_iter().flatten() {
        out.extend(types(child));
    }
    out
}

fn text_of(value: &Value) -> String {
    match value["text"].as_str() {
        Some(text) => text.to_string(),
        None => value["content"]
            .as_array()
            .into_iter()
            .flatten()
            .map(text_of)
            .collect(),
    }
}

fn paragraph_doc(text: &str) -> Document {
    Document {
        content: vec![Node::from(NodeKind::Paragraph {
            content: Some(vec![Node::from(NodeKind::Text {
                text: text.to_string(),
                marks: None,
            })]),
        })],
    }
}

#[test]
fn non_canonical_input_normalizes_then_stays_stable() {
    let cases = [
        ("_em_ and __strong__\n", "*em* and **strong**\n"),
        ("> [!info] Note\n> Body\n", "> [!INFO] Note\n> Body\n"),
        ("Text", "Text\n"),
        ("Text\n\n\n", "Text\n"),
        (
            "| a | bb |\n| --- | --- |\n| ccc | d |\n",
            "| a   | bb  |\n| --- | --- |\n| ccc | d   |\n",
        ),
        (
            "~~~\n```\ninner\n```\n~~~\n",
            "````\n```\ninner\n```\n````\n",
        ),
        ("`````js\nplain\n`````\n", "```js\nplain\n```\n"),
        (
            "Visit https://example.com/path] ok\n",
            "Visit [https://example.com/path\\]](https://example.com/path]) ok\n",
        ),
        (
            "Link https://example.com/?q=[x] end\n",
            "Link [https://example.com/?q=\\[x\\]](https://example.com/?q=[x]) end\n",
        ),
        (
            "[a](https://x.y 'say \"hi\"')\n",
            "[a](https://x.y \"say \\\"hi\\\"\")\n",
        ),
        ("[a [b] c](https://x.y)\n", "[a \\[b\\] c](https://x.y)\n"),
        (
            "- a\n  ```\n  x\n  ```\n  \\*b\n",
            "- a\n  ```\n  x\n  ```\n\n  \\*b\n",
        ),
        ("\\\nA\n", "A\n"),
        ("- ` ` x\n", "- x\n"),
        ("# a [0 ](u)\n", "# a [0](u)\n"),
        ("- a&#32;\n", "- a\n"),
        ("## **a**&#9;\n", "## **a**\n"),
        ("> - a&#32;\n", "> - a\n"),
        ("1. a&#32;\n2. b\n", "1. a\n2. b\n"),
        (
            "1. a\n   > [!INFO]\n   > A [A ](https://x.y/0)\n",
            "1. a\n   > [!INFO]\n   > A [A](https://x.y/0)\n",
        ),
        ("- A\nb #\nc\n", "- A\n  b #\n\nc\n"),
        ("1. a\n\n   p\n   q\n", "1. a\n\n   p\n   q\n"),
        (
            "1. x\n   - a\n   b #\n   c\n",
            "1. x\n   - a\n     b #\n\n   c\n",
        ),
        ("- ```\n  x\n  ```\n", "- &nbsp;\n  ```\n  x\n  ```\n"),
        ("- &#32;\n  - b\n", "- &nbsp;\n  - b\n"),
        (
            "1. &nbsp;\n   ```\n   x\n   ```\n",
            "1. &nbsp;\n   ```\n   x\n   ```\n",
        ),
        ("1.\n", "1. \n"),
        ("1.\n2. b\n", "1. \n2. b\n"),
        ("1. a\n\n   1.\n", "1. a\n   1. &nbsp;\n"),
        ("- a\n  1.\n", "- a\n  1. &nbsp;\n"),
        ("1.\n   - a\n", "1. &nbsp;\n   - a\n"),
        ("- a\n\n  -\n", "- a\n  - &nbsp;\n"),
        ("- a\n  - b\n  -\n", "- a\n  - b\n  - &nbsp;\n"),
        // A `-` right under an item's text underlines it as a heading (CommonMark
        // setext), so it is not an item.
        ("- a\n  -\n", "- ## a\n"),
        ("- # a\n", "- # a\n"),
        ("1. ## a\n   - b\n2. c\n", "1. ## a\n   - b\n2. c\n"),
        ("- &nbsp;\n  # a\n", "- # a\n"),
        ("- [ ] # a\n", "- [ ] \\# a\n"),
        (
            "1. ```js\n   if x:\n     y\n\n   1. z\n   ```\n   after\n2. b\n",
            "1. &nbsp;\n   ```js\n   if x:\n     y\n   \n   1. z\n   ```\n\n   after\n2. b\n",
        ),
        ("1. ```x``` b\n", "1. `x` b\n"),
        (
            "- [ ] ```\n  x\n    y\n  ```\n",
            "- [ ] \n  ```\n  x\n    y\n  ```\n",
        ),
        (
            "- [x] ```\n      x\n        y\n      ```\n      after\n",
            "- [x] \n  ```\n  x\n    y\n  ```\n\n  after\n",
        ),
        (
            "- a\n- [ ] ```js\n  x\n  ```\n",
            "- a\n\n- [ ] \n  ```js\n  x\n  ```\n",
        ),
        (
            "- [ ] \n  | x   | y   |\n  | --- | --- |\n  | 1   | 2   |\n",
            "- [ ] \n  | x   | y   |\n  | --- | --- |\n  | 1   | 2   |\n",
        ),
        (
            "1. a\n   <details>\n   <summary>s</summary>\n\n   b\n\n   </details>\n2. c\n",
            "1. a\n   <details>\n   <summary>s</summary>\n   \n   b\n   \n   </details>\n2. c\n",
        ),
        (
            "1. a\n<details>\n<summary>s</summary>\n\nb\n\n</details>\n",
            "1. a\n\n<details>\n<summary>s</summary>\n\nb\n\n</details>\n",
        ),
        (
            "1. a\n   ![[b.png]]\n2. c\n   | x   |\n   | --- |\n   | y   |\n",
            "1. a\n   ![[b.png]]\n2. c\n   | x   |\n   | --- |\n   | y   |\n",
        ),
        ("1.\n\n1. a\n   ![[b.png]]\n", "1. \n2. a\n   ![[b.png]]\n"),
        (
            "1. a\n   - b\n     1. x\n     2. y\n   - c\n",
            "1. a\n   - b\n     1. x\n     2. y\n   - c\n",
        ),
        ("1. a\n   - b\n     1.\n", "1. a\n   - b\n     1. &nbsp;\n"),
        ("1. a\n   1. b\n\n   c\n", "1. a\n   1. b\n\n   c\n"),
        (
            "1. a\n   ```\n   1. x\n   ```\n",
            "1. a\n   ```\n   1. x\n   ```\n",
        ),
        ("1. a\n    1. b\n   2. c\n", "1. a\n   1. b\n   2. c\n"),
        ("a\n\n  ```js\n  x\n  ```\n", "a\n\n```js\nx\n```\n"),
        ("- a\n\n  ---\n- b\n", "- a\n\n  ---\n- b\n"),
        (
            "- a\n  1. x\n\n  > q\n\n  ![[b.png]]\n",
            "- a\n  1. x\n\n  > q\n\n  ![[b.png]]\n",
        ),
        ("a\nb\n---\n", "## a b\n"),
        ("***\n\na\n\n***\n", "***\n\na\n\n---\n"),
        ("---\n", "***\n"),
        ("--- \n---\na\n", "***\n\n---\n\na\n"),
        // Below a blank line it opens no frontmatter.
        ("\n\n---\n", "\n\n---\n"),
        (
            "- x\n\n- [x] a\n\n  b [c ](u)\n- [x] d\n",
            "- x\n\n- [x] a\n\n  b [c](u)\n- [x] d\n",
        ),
    ];
    for (input, canonical) in cases {
        assert_eq!(round_trip(input), canonical, "input {input:?}");
        assert_eq!(round_trip(canonical), canonical, "canonical {canonical:?}");
    }
}

// Left first by an edit, a rule must not turn the text below it into frontmatter.
#[test]
fn a_rule_never_opens_a_note_as_a_fence() {
    let doc = parse("a\n\n---\n\nid: b\n\n---\n");
    let without_text = Document {
        content: doc.content[1..].to_vec(),
    };
    assert_eq!(serialize(&without_text), "***\n\nid: b\n\n---\n");
    let mut emptied = doc;
    emptied.content[0] = Node::from(NodeKind::Paragraph { content: None });
    let markdown = serialize(&emptied);
    assert_ne!(markdown.lines().next(), Some("---"), "{markdown:?}");
    assert_eq!(round_trip(&markdown), markdown);
}

#[test]
fn prose_is_never_misread_as_syntax() {
    for markdown in ["It costs $5 and $10 per seat.\n", ""] {
        assert_eq!(round_trip(markdown), markdown);
    }
}

#[test]
fn toggles_parse_into_a_summary_and_a_body() {
    let doc = to_json(&parse(
        "<details>\n<summary>Title *here*</summary>\n\nBody\n\n<details>\n<summary>Inner</summary>\n\n</details>\n\n</details>\n",
    ));
    let content = doc["content"].as_array().expect("content");
    assert_eq!(content.len(), 1);
    let summary = &content[0]["content"][0];
    assert_eq!(summary["type"], "detailsSummary");
    assert_eq!(summary["content"][0]["text"], "Title ");
    assert_eq!(summary["content"].as_array().map(Vec::len), Some(2));
    let body: Vec<&Value> = content[0]["content"][1]["content"]
        .as_array()
        .expect("body")
        .iter()
        .collect();
    assert_eq!(
        body.iter()
            .map(|b| b["type"].as_str().unwrap_or(""))
            .collect::<Vec<_>>(),
        ["paragraph", "details"]
    );
}

#[test]
fn toggles_stay_text_when_never_closed() {
    let doc = to_json(&parse("<details>\n<summary>Open</summary>\n\nNo end\n"));
    assert!(!types(&doc).contains(&"details".to_string()));
}

#[test]
fn toggles_and_callouts_keep_paragraphs_in_a_list_item() {
    for markdown in [
        "- a\n  <details>\n  <summary>x</summary>\n  \n  y\n  \n  </details>\n",
        "- a\n  > [!INFO]\n  > y\n",
    ] {
        let doc = to_json(&parse(markdown));
        let body = &doc["content"][0]["content"][0]["content"][1];
        let listed = types(body);
        assert_eq!(
            listed[listed.len() - 2..],
            ["paragraph", "text"],
            "{markdown:?}"
        );
        assert_eq!(round_trip(markdown), markdown);
    }
}

#[test]
fn toggles_ignore_the_upstream_colon_syntax() {
    let doc = to_json(&parse(":::detailsSummary\nText\n:::\n"));
    assert!(!types(&doc).contains(&"detailsSummary".to_string()));
}

#[test]
fn literal_text_survives_serialize_then_parse() {
    let literals = [
        "# not a heading",
        "1. not a list",
        "1) not a list",
        "- not a list",
        "+ not a list",
        "> not a quote",
        "---",
        "===",
        "$$ not block math",
        "$$x$$ typed literally",
        "a $$ b mid-line",
        "It costs $5 and $10 per seat.",
        "Formula $x$ typed literally",
        "snake_case_name and _leading underscore",
        "array[0] and dict[\"k\"]",
        "[decision] tagged text",
        "[link text](not-a-link)",
        "[ ] fake checkbox",
        "[[not a wikilink]]",
        "![[not-an-embed.png]]",
        "C:\\Users\\me and \\* star",
        "about ~5 minutes",
        "~~not struck~~",
        "a * b * c",
        "`not code`",
        "<mark data-c=\"c1\">fake</mark>",
        "<b>not html</b> & &amp; literal",
        "<details>",
        "</details>",
    ];
    for text in literals {
        let markdown = serialize(&paragraph_doc(text));
        let reparsed = to_json(&parse(&markdown));
        let content = reparsed["content"].as_array().expect("content");
        assert_eq!(content.len(), 1, "{text:?} as {markdown:?}");
        assert_eq!(content[0]["type"], "paragraph", "{text:?}");
        assert_eq!(text_of(&reparsed), text, "{text:?} as {markdown:?}");
        assert_eq!(round_trip(&markdown), markdown, "{text:?}");
    }
}

// docs/agent/03 §3, Page Embeds: a page or section embed is an embed block kept as typed.
#[test]
fn page_and_section_embeds_round_trip_unchanged() {
    for (markdown, src) in [
        ("![[plan]]\n", "plan"),
        ("![[projects/plan#Goals]]\n", "projects/plan#Goals"),
        ("![[Road plan#Next steps|Plan]]\n", "Road plan#Next steps"),
    ] {
        let doc = to_json(&parse(markdown));
        assert_eq!(doc["content"][0]["type"], "fileEmbed", "{markdown:?}");
        assert_eq!(doc["content"][0]["attrs"]["src"], src, "{markdown:?}");
        assert_eq!(round_trip(markdown), markdown);
    }
    let mixed = "Intro\n\n![[plan#Goals]]\n\nAfter\n";
    assert_eq!(round_trip(mixed), mixed);
}

// docs/03 §3: only http, https, mailto and relative hrefs become links.
#[test]
fn only_web_mail_and_relative_addresses_become_links() {
    for (markdown, link) in [
        ("[a](https://x.y)\n", true),
        ("[a](MAILTO:me@x.y)\n", true),
        ("[a](notes/b.md)\n", true),
        ("[a](<My note: b.md>)\n", true),
        ("[a](obsidian://x)\n", false),
        ("[a](javascript:alert(1))\n", false),
        ("[a](java&#115;cript:x)\n", false),
        ("[a](java&Tab;script&colon;x)\n", false),
        ("[a](< javascript:x>)\n", false),
        ("[a](DATA:text/html,x)\n", false),
        ("[a](file:///etc/passwd)\n", false),
        ("<file:///etc/passwd>\n", false),
        ("![a](data:image/png,x)\n", false),
    ] {
        let doc = to_json(&parse(markdown));
        let mark = &doc["content"][0]["content"][0]["marks"][0]["type"];
        assert_eq!(
            mark,
            if link { "link" } else { "plainLink" },
            "{markdown:?}"
        );
        if !link {
            assert_eq!(text_of(&doc), markdown.trim_end(), "{markdown:?}");
        }
    }
}

#[test]
fn links_with_other_schemes_are_saved_as_written() {
    for markdown in [
        "see [a *b* \\_c](obsidian://x?a=1&b=2 \"t\") end\n",
        "x [**a**][r] y\n\n[r]: obsidian://x \"t\"\n",
        "[r][]\n\n[r]: obsidian://x \"t\"\n",
        "[r]\n\n[r]: obsidian://x \"t\"\n",
        "1. [a][r]\n\n[r]: obsidian://x \"t\"\n",
        "- [ ] [a][r]\n\n[r]: obsidian://x \"t\"\n",
        "<details>\n<summary>[a][r]</summary>\n\nb\n\n</details>\n\n[r]: obsidian://x \"t\"\n",
        "[a]\\(b)\n\n[a]: slack://x\n",
        "[a]: obsidian://x\n[b]: <slack://y z>\ntext\n",
        "> [a]: obsidian://x\n",
        "[a]: obsidian://x\n[a]: slack://y\n",
        "<obsidian://x>\n",
        "call <tel:123> *now*\n",
        "![a](obsidian://x \"t\")\n",
        "t ![a][r] u\n\n[r]: obsidian://x \"t\"\n",
        "[![a](slack://x)](https://s.t)\n",
        "**x [a](slack://y) z**\n",
        "| a                 | b   |\n| ----------------- | --- |\n| [`c\\|d`](obs://x) | e   |\n",
        "[a](JaVaScript:alert(1))\n",
        "[a](java&#115;cript&colon;x)\n",
        "[a](< javascript:x>)\n",
        "[a](data:text/html,<b>x</b>)\n",
        "<file:///etc/passwd>\n",
        "\\[a](obsidian://x)\n",
    ] {
        assert_eq!(round_trip(markdown), markdown);
    }
}

#[test]
fn images_and_unused_definitions_are_saved_as_written() {
    for markdown in [
        "![a](https://x.y/i.png)\n",
        "t ![a *b* \\_c](https://x.y/i.png \"t\") u\n",
        "![](https://x.y/i.png)\n",
        "![a](img/x.png)\n",
        "![a](<img/x y.png> 't')\n",
        "![a][r] ![r][] ![r]\n\n[r]: https://x.y/i.png \"t\"\n",
        "[![a](https://i.j/k.svg \"t\")](https://x.y \"u\")\n",
        "[![a \\[x\\]](k.svg) \\[b\\](c)](https://x.y)\n",
        "- ![a](i)\n  - b ![c](d)\n",
        "1. ![a](i)\n",
        "- [ ] ![a](i)\n",
        "> ![a](i)\n",
        "## a ![b](i) c\n",
        "| ![a](i)    | b            |\n| ---------- | ------------ |\n| ![a\\|b](i) | [![c](d)](e) |\n",
        "**![a](i)![b](j) c**\n",
        "![a](i)**![b](j) c**\n",
        "![a](i)\n![b](j)\n",
        "![a](i)\n\n![[b.png]]\n",
        "a\\![b](https://x.y)\n",
        "!\\[a](i)\n",
        "a [](https://x.y \"t\") b\n",
        "a\n\n[r]: https://x.y \"t\"\n[s]: <b c>\ntext\n",
        "- a\n\n  [r]: https://x.y\n- b\n",
        "> a\n>\n> [r]: https://x.y\n",
        "[r]: u\n\\![[p]] b\n",
        "[r]: https://x.y\n[r]: https://x.z\n",
        "\\[r] !\\[r]\n\n[r]: https://x.y\n",
        "![a [r] b](i)\n\n[r]: https://x.y\n",
    ] {
        assert_eq!(round_trip(markdown), markdown);
    }
}

#[test]
fn a_definition_goes_once_only_links_with_its_address_use_it() {
    for (markdown, expected) in [
        (
            "[a][r]\n\n[r]: https://x.y \"t\"\n",
            "[a](https://x.y \"t\")\n",
        ),
        (
            "[a][r]\n\n[r]: https://x.y\n[r]: https://x.y\n",
            "[a](https://x.y)\n",
        ),
        (
            "[a][r] ![b][r]\n\n[r]: https://x.y\n",
            "[a](https://x.y) ![b][r]\n\n[r]: https://x.y\n",
        ),
        (
            "[![a][i]][p]\n\n[i]: https://i.j\n[p]: https://x.y\n",
            "[![a][i]](https://x.y)\n\n[i]: https://i.j\n",
        ),
        (
            "<b>[a][r]</b>\n\n[r]: https://x.y\n",
            "&lt;b&gt;\\[a]\\[r]&lt;/b&gt;\n\n[r]: https://x.y\n",
        ),
        (
            "- x\n- [ ] b\n\n  [a][r]\n\n[r]: https://x.y\n",
            "- x\n\n- [ ] b\n\n  [a](https://x.y)\n",
        ),
    ] {
        assert_eq!(round_trip(markdown), expected);
        assert_eq!(round_trip(expected), expected);
    }
}

#[test]
fn an_edited_link_with_another_scheme_is_saved_as_its_text() {
    let doc = json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [
        { "type": "text", "text": "[a](obsidian://x", "marks": [{ "type": "plainLink" }] },
        { "type": "text", "text": " *b*" },
    ] }] });
    assert_eq!(stable_markdown(&doc), "\\[a](obsidian://x \\*b\\*\n");
}

#[test]
fn uneven_tables_stay_text() {
    for (markdown, expected) in [
        (
            "| Name | Age |\n| --- |\n| Bob | 3 |\n",
            "| Name | Age |\n| --- |\n| Bob | 3 |\n",
        ),
        (
            "| Name |\n| --- | --- |\n| Bob | 3 |\n",
            "| Name |\n| --- | --- |\n| Bob | 3 |\n",
        ),
        (
            "a\n| N | A |\n| --- |\n| B | 3 |\nb\n",
            "a\n| N | A |\n| --- |\n| B | 3 |\nb\n",
        ),
        (
            "- x\n  | N | A |\n  | --- |\n  | B | 3 |\n",
            "- x\n  | N | A |\n  | --- |\n  | B | 3 |\n",
        ),
        (
            "- | N | A |\n  | --- |\n  | B | 3 |\n",
            "- | N | A |\n  | --- |\n  | B | 3 |\n",
        ),
        (
            "- [ ] x\n  | N | A |\n  | --- |\n",
            "- [ ] x\n  | N | A |\n  | --- |\n",
        ),
        (
            "1. x\n   | N | A |\n   | --- |\n",
            "1. x\n| N | A |\n| --- |\n",
        ),
        (
            "> | N | A |\n> | --- |\n> | B | 3 |\n",
            "> | N | A |\n> | --- |\n> | B | 3 |\n",
        ),
        (
            "| N | A |\n| :-- |\n| B | 3 |\n",
            "| N | A |\n| :-- |\n| B | 3 |\n",
        ),
        (
            "| a \\| b | c |\n| --- | --- | --- |\n",
            "| a | b | c |\n\\| --- | --- | --- |\n",
        ),
        (
            "x | y | z\n--- | ---\n1 | 2 | 3\n",
            "x | y | z\n\\--- | ---\n1 | 2 | 3\n",
        ),
        (
            "a\n| N | A |\n| --- |\n| x | y |\n| --- | --- |\n| 1 | 2 |\n",
            "a\n| N | A |\n| --- |\n\n| x   | y   |\n| --- | --- |\n| 1   | 2   |\n",
        ),
        ("a | b\n\\| --- | --- |\n", "a | b\n\\| --- | --- |\n"),
    ] {
        assert!(
            !types(&to_json(&parse(markdown)))[1].contains("table"),
            "{markdown:?}"
        );
        assert_saves_as(markdown, expected);
    }
}

#[test]
fn table_rows_of_another_length_keep_their_cells() {
    for (markdown, expected) in [
        (
            "| N | A |\n| :-: | --: |\n| 1 | 2 | 3 |\n",
            "| N   | A   |     |\n| :---: | ---: | --- |\n| 1   | 2   | 3   |\n",
        ),
        (
            "| N | A |\n| --- | --- |\n| 1 | 2 | |\n",
            "| N   | A   |\n| --- | --- |\n| 1   | 2   |\n",
        ),
        (
            "| N | A |\n| --- | --- |\n| 1 |\n",
            "| N   | A   |\n| --- | --- |\n| 1   |     |\n",
        ),
    ] {
        assert_saves_as(markdown, expected);
    }
}

#[test]
fn a_code_language_with_a_backtick_keeps_its_tildes() {
    for markdown in ["~~~a`b\nx\n~~~\n", "~~~~a`b\n~~~\n~~~~\n"] {
        assert_eq!(round_trip(markdown), markdown);
    }
}

#[test]
fn block_lookalike_after_a_hard_break() {
    let doc = json!({
        "type": "doc",
        "content": [{
            "type": "paragraph",
            "content": [
                { "type": "text", "text": "First line" },
                { "type": "hardBreak" },
                { "type": "text", "text": "# second line" },
            ],
        }],
    });
    let markdown = md_codec::serialize_json(&doc.to_string()).expect("valid JSON");
    assert_eq!(to_json(&parse(&markdown)), doc);
}

#[test]
fn hard_break_after_a_space_keeps_the_space() {
    let doc = json!({
        "type": "doc",
        "content": [{
            "type": "paragraph",
            "content": [
                { "type": "text", "text": "A " },
                { "type": "hardBreak" },
                { "type": "text", "text": "0" },
            ],
        }],
    });
    let markdown = md_codec::serialize_json(&doc.to_string()).expect("valid JSON");
    assert_eq!(markdown, "A \\\n0\n");
    assert_eq!(to_json(&parse(&markdown)), doc);
}

#[test]
fn hard_break_at_paragraph_start_is_dropped_once() {
    assert_eq!(round_trip("\\\nA\n"), "A\n");
    assert_eq!(round_trip("\\\n\\\nA\n"), "A\n");
    assert_eq!(round_trip("A\n"), "A\n");
}

fn text_block(kind: &str, text: &str) -> Value {
    json!({ "type": kind, "content": [{ "type": "text", "text": text }] })
}

fn serialize_value(doc: &Value) -> String {
    md_codec::serialize_json(&doc.to_string()).expect("valid JSON")
}

// Serializes `doc`, checks the output stays put, and returns it.
fn stable_markdown(doc: &Value) -> String {
    let markdown = serialize_value(doc);
    assert_eq!(round_trip(&markdown), markdown, "doc {doc}");
    markdown
}

#[test]
fn leading_space_in_list_item_is_dropped() {
    for (list, marker) in [("bulletList", "-"), ("orderedList", "1.")] {
        let doc = json!({
            "type": "doc",
            "content": [{
                "type": list,
                "content": [{ "type": "listItem", "content": [text_block("paragraph", " a")] }],
            }],
        });
        assert_eq!(stable_markdown(&doc), format!("{marker} a\n"));
    }
}

#[test]
fn trailing_space_in_heading_is_dropped() {
    let doc = json!({
        "type": "doc",
        "content": [{
            "type": "heading",
            "attrs": { "level": 2 },
            "content": [{ "type": "text", "text": "a\t " }],
        }],
    });
    assert_eq!(stable_markdown(&doc), "## a\n");
}

#[test]
fn task_item_edge_spaces_are_dropped() {
    let doc = json!({
        "type": "doc",
        "content": [{
            "type": "taskList",
            "content": [{
                "type": "taskItem",
                "attrs": { "checked": false },
                "content": [text_block("paragraph", " a ")],
            }],
        }],
    });
    assert_eq!(stable_markdown(&doc), "- [ ] a\n");
}

#[test]
fn trailing_backslash_before_space_in_list_item_stays_escaped() {
    let doc = json!({
        "type": "doc",
        "content": [{
            "type": "bulletList",
            "content": [{ "type": "listItem", "content": [text_block("paragraph", "a\\ ")] }],
        }],
    });
    assert_eq!(stable_markdown(&doc), "- a\\\\\n");
}

#[test]
fn edge_spaces_the_parser_keeps_are_unchanged() {
    // Trailing spaces survive anywhere but a list's last line.
    assert_eq!(round_trip("- a \n- b\n"), "- a \n- b\n");
    assert_eq!(round_trip("- a\n\n  b \n\n  c\n"), "- a\n\n  b \n\n  c\n");
    let doc = json!({ "type": "doc", "content": [text_block("paragraph", " a ")] });
    assert_eq!(serialize_value(&doc), " a \n");
    let quote = json!({
        "type": "doc",
        "content": [{ "type": "blockquote", "content": [text_block("paragraph", "a ")] }],
    });
    assert_eq!(serialize_value(&quote), "> a \n");
}

fn list_of(list: &str, items: Vec<Vec<Value>>) -> Value {
    let items: Vec<Value> = items
        .into_iter()
        .map(|content| json!({ "type": "listItem", "content": content }))
        .collect();
    json!({ "type": list, "content": items })
}

fn two_line_paragraph() -> Value {
    json!({
        "type": "paragraph",
        "content": [
            { "type": "text", "text": "b #" },
            { "type": "hardBreak" },
            { "type": "text", "text": "c" },
        ],
    })
}

#[test]
fn list_item_continuation_lines_are_indented() {
    let bullet = list_of("bulletList", vec![vec![two_line_paragraph()]]);
    let doc = json!({ "type": "doc", "content": [bullet] });
    assert_eq!(stable_markdown(&doc), "- b #  \n  c\n");

    // An ordered item keeps lazy lines in the item.
    let ordered = list_of("orderedList", vec![vec![two_line_paragraph()]]);
    let doc = json!({ "type": "doc", "content": [ordered] });
    assert_eq!(stable_markdown(&doc), "1. b #  \nc\n");

    let nested = list_of(
        "bulletList",
        vec![vec![text_block("paragraph", "a"), bullet.clone()]],
    );
    let doc = json!({ "type": "doc", "content": [nested] });
    assert_eq!(stable_markdown(&doc), "- a\n  - b #  \n    c\n");

    let in_ordered = list_of(
        "orderedList",
        vec![vec![text_block("paragraph", "a"), bullet]],
    );
    let doc = json!({ "type": "doc", "content": [in_ordered] });
    assert_eq!(stable_markdown(&doc), "1. a\n   - b #  \n     c\n");
}

// Checks `markdown` saves as `expected`, which then stays put.
fn assert_saves_as(markdown: &str, expected: &str) {
    assert_eq!(round_trip(markdown), expected, "input {markdown:?}");
    assert_eq!(round_trip(expected), expected, "input {markdown:?}");
}

#[test]
fn emphasis_after_code_spans_is_kept() {
    // A code span holding backticks, or ending in a backslash.
    assert_saves_as("`` 0 ``` `` *a* `b`\n", "` 0 ``` ` *a* `b`\n");
    assert_saves_as("`\\` *a* `b`\n", "`\\` *a* `b`\n");
    assert_saves_as("`\\` ~~a~~ `b`\n", "`\\` ~~a~~ `b`\n");
    // Backticks in a link address, a tag, a wikilink or math open no code span.
    for unit in ["[a](u`x)", "[[a`b]]", "$`$"] {
        let markdown = format!("{unit} *b* `c`\n");
        assert_saves_as(&markdown, &markdown);
    }
    // Emphasis marks inside a code span stay code.
    assert_saves_as("*a `b*` c*\n", "*a `b*` c*\n");
}

#[test]
fn emphasis_before_an_escaped_emoji_is_kept() {
    assert_saves_as("*a*\\😀\n", "*a*\\😀\n");
    // Once a panic.
    assert_saves_as("*b*😀~~\\😀\n", "*b*😀\\~\\~\\😀\n");
}

#[test]
fn literal_brackets_never_become_a_link_or_definition() {
    assert_saves_as(
        "[\n[0 \\](https://x.y/a)\n",
        "[\n\\[0 \\]([https://x.y/a](https://x.y/a))\n",
    );
    assert_saves_as("\\[a\nb](u)\n", "[a\nb\\](u)\n");
    assert_saves_as("\\[a *b* c](u)\n", "[a *b* c\\](u)\n");
    assert_saves_as("\\[a\nb]: c\n", "[a\nb\\]: c\n");
    // No label can end here, so nothing is escaped.
    for markdown in ["q [*a*]: c\n", "[a] b](u)\n", "[1] (a)\n"] {
        assert_saves_as(markdown, markdown);
    }
}

#[test]
fn trailing_hash_in_a_heading_is_kept() {
    assert_saves_as("# a \\#\n", "# a \\#\n");
    assert_saves_as("# a # #\n", "# a \\#\n");
    assert_saves_as("# C#\n", "# C#\n");
}

#[test]
fn literal_bracket_before_a_wikilink_stays_out_of_it() {
    for (markdown, expected) in [
        ("\\[[[w]]\n", "\\[[[w]]\n"),
        ("\\[[[w|a]](u)\n", "\\[[[w|a]](u)\n"),
        ("*[*[[w]]\n", "*[*[[w]]\n"),
    ] {
        assert_saves_as(markdown, expected);
    }
}

#[test]
fn neighbouring_numbered_lists_stay_apart() {
    for (markdown, expected) in [
        ("1. a\n\n1) b\n\n1. c\n", "1. a\n\n1) b\n\n1. c\n"),
        ("- a\n  1. b\n\n  3) c\n", "- a\n  1. b\n\n  3) c\n"),
        (
            "<details>\n<summary>s</summary>\n\n1. a\n\n1) b\n\n</details>\n",
            "<details>\n<summary>s</summary>\n\n1. a\n\n1) b\n\n</details>\n",
        ),
        ("1. a\n2) b\n", "1. a\n2. b\n"),
        ("1) a\n\n1) b\n", "1. a\n2. b\n"),
    ] {
        assert_saves_as(markdown, expected);
    }
}

#[test]
fn blocks_in_items_settle_on_the_first_save() {
    for (markdown, expected) in [
        ("1. a\n   - b\n\n   i. c\n", "1. a\n   - b\n\n   i. c\n"),
        (
            "- a\n  - b\n    # c\n  i. d\n  ii. e\n",
            "- a\n  - b\n    # c\n  i. d\n  ii. e\n",
        ),
        ("1. a\n   >\n2. b\n", "1. a\n2. b\n"),
        ("1.\n   ##\n   a\n", "1. &nbsp;\n   ## \n\n   a\n"),
        ("1. a\n   b. \n", "1. a\n   b. &nbsp;\n"),
    ] {
        assert_saves_as(markdown, expected);
    }
}

#[test]
fn text_around_raw_html_and_quotes_settles_on_the_first_save() {
    for (markdown, expected) in [
        ("<b>\nq\\\nr\n", "&lt;b&gt;\nq\\\\\nr\n"),
        ("> 1. \nb\n", "> 1. \n\nb\n"),
    ] {
        assert_saves_as(markdown, expected);
    }
}

#[test]
fn neighbouring_numbered_lists_from_the_editor_stay_apart() {
    let list = |text: &str| {
        json!({ "type": "orderedList", "content": [
            { "type": "listItem", "content": [text_block("paragraph", text)] },
        ] })
    };
    let doc = json!({ "type": "doc", "content": [list("a"), list("b"), list("c")] });
    assert_eq!(stable_markdown(&doc), "1. a\n\n1) b\n\n1. c\n");
}

// The cases both codecs read from one file.
#[test]
fn initials_letters_and_numbers_are_saved_as_written() {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../src/editor/__tests__/lettersAndNumbers.json"
    ))
    .expect("cases");
    let text = |value: &Value| value.as_str().expect("text").to_string();
    for case in cases["saves"].as_array().expect("saves") {
        assert_saves_as(&text(&case[1]), &text(&case[2]));
    }
    for case in cases["typed"].as_array().expect("typed") {
        let paragraphs = case[1].as_array().expect("paragraphs");
        let content: Vec<Value> = paragraphs
            .iter()
            .map(|paragraph| text_block("paragraph", &text(paragraph)))
            .collect();
        let doc = json!({ "type": "doc", "content": content });
        let markdown = serialize_value(&doc);
        assert_eq!(markdown, text(&case[2]));
        assert_eq!(to_json(&parse(&markdown)), doc, "{markdown:?}");
    }
}

#[test]
fn letters_typed_in_a_lettered_list_stay_in_their_item() {
    let list = |items: &[&str]| {
        let items: Vec<Value> = items
            .iter()
            .map(|text| json!({ "type": "listItem", "content": [text_block("paragraph", text)] }))
            .collect();
        json!({ "type": "orderedList", "attrs": { "type": "a" }, "content": items })
    };
    let doc = json!({ "type": "doc", "content": [
        list(&["x\nb. y", "z"]),
        text_block("paragraph", "c. w"),
    ] });
    let markdown = serialize_value(&doc);
    assert_eq!(markdown, "a. x\n   b. y\nb. z\n\nc\\. w\n");
    assert_eq!(to_json(&parse(&markdown)), doc);
}

// Notes whose save once dropped text, read by both codecs from one file.
#[test]
fn text_next_to_tables_lists_and_links_is_kept() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../src/editor/__tests__/keptText.json"))
            .expect("cases");
    for case in &cases {
        let text = |key: &str| case[key].as_str().expect("text");
        assert_saves_as(text("markdown"), text("saved"));
    }
}

// The items without text are read while the list around them is.
#[test]
fn a_loose_list_of_empty_items_in_a_task_is_read() {
    let markdown = "- -\n  - [ ]\n    -\n\n\t- [ ] x";
    let saved = "- &nbsp;\n  - &nbsp;\n  - [ ] \n    - &nbsp;\n    - [ ] x\n";
    assert_saves_as(markdown, saved);
}
