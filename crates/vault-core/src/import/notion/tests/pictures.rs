use super::*;

// The page's body after an import, with `x.png` in the zip.
fn body_with_a_picture(page: &str) -> String {
    let mut f = fixture();
    let zip = f.zip(
        "export.zip",
        &[(&md("Home", HOME_ID), page.as_bytes()), ("x.png", PNG)],
    );
    f.import(&zip);
    f.body(&format!("{IMPORT}/home.md"))
}

// The editor reads `body` with its picture as a picture and none of it as code. An embed
// indented past its list item's text is no picture: it becomes `!` and a page link.
fn assert_reads_well(body: &str) {
    let json = md_codec::parse_to_json(body);
    assert!(json.contains("\"fileEmbed\""), "no picture:\n{body}");
    assert!(!json.contains("\"codeBlock\""), "code:\n{body}");
}

#[test]
fn text_beside_an_image_in_a_toggle_stays_text() {
    let body = body_with_a_picture(
        "# Home\n\n<details>\n<summary>More</summary>\n    Before.\n    \n    ![a](x.png)\n    \n    After.\n</details>\n",
    );
    assert_reads_well(&body);
    assert!(body.contains("\nBefore.\n"), "{body}");
    assert!(body.contains("\nAfter.\n"), "{body}");
}

// Notion indents what is nested under any block.
#[test]
fn an_image_nested_under_a_block_that_is_no_list_item_stays_a_picture() {
    for above in ["Intro.", "## Part", "- Item\n\nAfter the list."] {
        let body = body_with_a_picture(&format!("# Home\n\n{above}\n\n    ![a](x.png)\n"));
        assert_reads_well(&body);
    }
}

#[test]
fn an_image_nested_under_a_paragraph_in_a_toggle_stays_a_picture() {
    let body = body_with_a_picture(
        "# Home\n\n<details>\n<summary>More</summary>\n    Intro.\n    \n        ![a](x.png)\n</details>\n",
    );
    assert_reads_well(&body);
    assert!(body.contains("\nIntro.\n"), "{body}");
}

// The toggle or callout moves to the left edge, which ends the list.
#[test]
fn an_image_after_a_toggle_or_callout_in_a_list_item_stays_a_picture() {
    for block in [
        "<details>\n    <summary>A</summary>\n        Text.\n    </details>",
        "<aside>\n    Tip.\n    </aside>",
    ] {
        let body = body_with_a_picture(&format!(
            "# Home\n\n- One\n    {block}\n    \n    ![a](x.png)\n"
        ));
        assert_reads_well(&body);
    }
}

// Past the end of the list, the sub-item's indent makes it code, not an item.
#[test]
fn an_image_in_a_sub_item_after_a_toggle_or_callout_stays_a_picture() {
    for block in [
        "<details>\n    <summary>A</summary>\n        Text.\n    </details>",
        "<aside>\n    Tip.\n    </aside>",
    ] {
        for sub_item in ["- Sub ![a](x.png)", "- Sub\n        \n        ![a](x.png)"] {
            let body = body_with_a_picture(&format!(
                "# Home\n\n- One\n    {block}\n    \n    {sub_item}\n"
            ));
            let json = md_codec::parse_to_json(&body);
            assert!(json.contains("\"fileEmbed\""), "no picture:\n{body}");
        }
    }
}

// Neither block's lines lose their indent, so the picture mustn't keep one.
#[test]
fn an_image_in_a_block_kept_as_written_stays_a_picture() {
    for page in [
        "- One\n    <aside>Tip\n    \n    ![a](x.png)\n    </aside>\n",
        "<details>\n    Text.\n    \n    ![a](x.png)\n</details>\n",
    ] {
        let body = body_with_a_picture(&format!("# Home\n\n{page}"));
        let json = md_codec::parse_to_json(&body);
        assert!(json.contains("\"fileEmbed\""), "no picture:\n{body}");
    }
}

// A tab reaches the next multiple of 4 columns.
#[test]
fn an_image_beside_an_item_indented_by_tabs_stays_a_picture() {
    for page in [
        "One\n\t- Two ![a](x.png)\n",
        "- One\n\t- Two\n\t\t- Three ![a](x.png)\n",
    ] {
        let body = body_with_a_picture(&format!("# Home\n\n{page}"));
        assert_reads_well(&body);
    }
}

// A toggle or callout loses its tabs as characters, not as columns.
#[test]
fn an_image_in_a_block_indented_by_tabs_stays_a_picture() {
    for page in [
        "<details>\n<summary>A</summary>\n\t\tText.\n\t\t\n\t\t![a](x.png)\n</details>\n",
        "<details>\n<summary>A</summary>\n\t- One\n\t\t- Two ![a](x.png)\n</details>\n",
        "<aside>\n\t\tTip.\n\t\t\n\t\t![a](x.png)\n</aside>\n",
    ] {
        let body = body_with_a_picture(&format!("# Home\n\n{page}"));
        assert_reads_well(&body);
    }
}

// The bodies of `pages`, imported together with `x.png`.
fn bodies_with_a_picture(pages: &[String]) -> Vec<String> {
    let mut f = fixture();
    let names: Vec<String> = (0..pages.len())
        .map(|at| md(&format!("Page{at}"), &format!("{:032x}", at + 1)))
        .collect();
    let mut entries: Vec<(&str, &[u8])> = names
        .iter()
        .zip(pages)
        .map(|(name, page)| (name.as_str(), page.as_bytes()))
        .collect();
    entries.push(("x.png", PNG));
    let zip = f.zip("export.zip", &entries);
    f.import(&zip);
    (0..pages.len())
        .map(|at| f.body(&format!("{IMPORT}/page{at}.md")))
        .collect()
}

// md-codec's numbered items take indent off by characters.
#[test]
fn an_image_in_a_tab_item_below_a_numbered_one_stays_a_picture() {
    for page in [
        "1. One\n\t- Two ![a](x.png)\n",
        "1. One\n\t- Two\n\t\t\n\t\t![a](x.png)\n",
        "10. One\n\t- Two\n\t\t- Three ![a](x.png)\n",
    ] {
        let body = body_with_a_picture(&format!("# Home\n\n{page}"));
        assert_reads_well(&body);
    }
}

// One to three levels of each kind of item, the picture beside or below the last.
#[test]
fn an_image_in_any_tab_layout_stays_a_picture() {
    const MARKERS: [&str; 6] = ["- ", "1. ", "10. ", "100. ", "- [ ] ", ""];
    let mut lists = Vec::new();
    for one in MARKERS {
        lists.push((format!("{one}One"), 0));
        for two in MARKERS {
            let list = format!("{one}One\n\t{two}Two");
            lists.push((list.clone(), 1));
            for three in ["- ", "1. "] {
                lists.push((format!("{list}\n\t\t{three}Three"), 2));
            }
        }
    }
    let pages: Vec<String> = lists
        .iter()
        .flat_map(|(list, level)| {
            let below = "\t".repeat(level + 1);
            [
                format!("{list} ![a](x.png)\n"),
                format!("{list}\n{below}\n{below}![a](x.png)\n"),
                format!("{list}\n{below}![a](x.png)\n"),
            ]
        })
        .collect();
    let missed: Vec<&String> = pages
        .iter()
        .zip(bodies_with_a_picture(&pages))
        .filter(|(_, body)| !md_codec::parse_to_json(body).contains("\"fileEmbed\""))
        .map(|(page, _)| page)
        .collect();
    assert!(
        missed.is_empty(),
        "{} of {}: {missed:#?}",
        missed.len(),
        pages.len(),
    );
}

// Only the fence's own indent becomes spaces.
#[test]
fn fenced_code_keeps_its_tabs() {
    for (code, kept) in [
        (
            "```\n\tlet a = 1;\n\t\tlet b\t= 2;\n```",
            "```\n\tlet a = 1;\n\t\tlet b\t= 2;\n```",
        ),
        (
            "~~~\n\t```\n\tstill code\n~~~",
            "~~~\n\t```\n\tstill code\n~~~",
        ),
        (
            "- One\n\t```\n\t\tlet a = 1;\n  short\n\t```",
            "- One\n    ```\n    \tlet a = 1;\n  short\n    ```",
        ),
        // Half of this tab is the code's.
        (
            "- One\n\n  ```\n\tlet a = 1;\n  ```",
            "- One\n\n  ```\n\tlet a = 1;\n  ```",
        ),
    ] {
        let body = body_with_a_picture(&format!("# Home\n\n{code}\n\nOne\tTwo\n"));
        assert!(body.contains(kept), "{body:?}");
        assert!(body.contains("\nOne\tTwo"), "{body:?}");
    }
}

// The picture below each shows that the code ends where it should.
#[test]
fn code_that_shows_a_fence_keeps_its_tabs() {
    for (code, kept) in [
        (
            "````md\n```js\n\tone\n```\n\ttwo\n````",
            "````md\n```js\n\tone\n```\n\ttwo\n````",
        ),
        (
            "~~~~md\n~~~\n\tone\n~~~\n\ttwo\n~~~~",
            "~~~~md\n~~~\n\tone\n~~~\n\ttwo\n~~~~",
        ),
        ("```md\n```js\n\tone\n```", "```md\n```js\n\tone\n```"),
        ("```\n``` text\n\tone\n```", "```\n``` text\n\tone\n```"),
        ("```\n```x```\n\tone\n```", "```\n```x```\n\tone\n```"),
        ("```\n\tone\n`````  ", "```\n\tone\n`````"),
        // Inline code opens no fence.
        (
            "```x``` text\n\n- One\n\n\t```\n\t\tone\n\t```",
            "```x``` text\n\n- One\n\n    ```\n    \tone\n    ```",
        ),
    ] {
        let body = body_with_a_picture(&format!("# Home\n\n{code}\n\n![a](x.png)\n"));
        assert!(body.contains(kept), "{body:?}");
        let json = md_codec::parse_to_json(&body);
        assert!(json.contains("\"fileEmbed\""), "no picture:\n{body}");
    }
}

#[test]
fn code_that_never_ends_keeps_its_tabs_and_pictures_as_written() {
    let code = "````\n```\n\tone\n```\n![a](x.png)";
    let body = body_with_a_picture(&format!("# Home\n\n{code}\n"));
    assert!(body.contains(code), "{body:?}");
}

// Its fences are equally long, so where it ends is unclear.
const CODE_SHOWING_CODE: &str = "```md\n```js\n\tone\n```\n```\n";

#[test]
fn a_picture_and_link_after_code_that_shows_a_code_block_are_imported() {
    let part = format!("{CODE_SHOWING_CODE}\n![a](x.png)\n\n[Top](Home%20{HOME_ID}.md)\n");
    let in_item = part.replace('\n', "\n    ");
    for page in [
        part.clone(),
        format!("- One\n\n    {in_item}\n"),
        format!("<aside>\nTip.\n\n{part}</aside>\n"),
        format!("<details>\n<summary>A</summary>\n\n{part}</details>\n"),
    ] {
        let body = body_with_a_picture(&format!("# Home\n\n{page}"));
        assert!(body.contains("\tone\n"), "{body:?}");
        assert!(body.contains("|x.png]]"), "no picture:\n{body}");
        assert!(body.contains("/home|Top]]"), "no link:\n{body}");
    }
}

#[test]
fn a_picture_after_a_block_with_code_that_shows_a_code_block_is_shown() {
    let in_item = CODE_SHOWING_CODE.replace('\n', "\n    ");
    for block in [
        format!("- One\n\n    {in_item}\n- Two\n"),
        format!("<aside>\nTip.\n\n{CODE_SHOWING_CODE}</aside>\n"),
    ] {
        let body = body_with_a_picture(&format!("# Home\n\n{block}\n![a](x.png)\n"));
        let json = md_codec::parse_to_json(&body);
        assert!(json.contains("\"fileEmbed\""), "no picture:\n{body}");
        assert!(!body.contains("<aside>"), "no callout:\n{body}");
    }
}

#[test]
fn an_image_near_a_fence_in_a_block_indented_by_tabs_stays_a_picture() {
    const FENCE: &str = "\t```\n\tif a:\n\t\tb\n\t```\n";
    for (open, close) in [
        ("<details>\n<summary>A</summary>", "</details>"),
        ("<aside>", "</aside>"),
    ] {
        for inner in [
            format!("\tText.\n\t\n{FENCE}\t\n\t![a](x.png)\n"),
            format!("\tText.\n\t\n\t![a](x.png)\n\t\n{FENCE}"),
            format!("{FENCE}\t\n\t- One ![a](x.png)\n"),
        ] {
            let body = body_with_a_picture(&format!("# Home\n\n{open}\n{inner}{close}\n"));
            let json = md_codec::parse_to_json(&body);
            assert!(json.contains("\"fileEmbed\""), "no picture:\n{body}");
            assert_eq!(json.matches("\"codeBlock\"").count(), 1, "{body}");
            assert!(json.contains("\"if a:\\n\\tb\""), "{json}");
        }
    }
}

// Real nesting, 2 spaces a level, each item's text 2 further in.
#[test]
fn an_embed_in_a_list_nested_too_deep_gets_a_capped_indent() {
    let items: String = (0..300)
        .map(|level| format!("{}- Item\n", "  ".repeat(level)))
        .collect();
    let body = body_with_a_picture(&format!(
        "# Home\n\n{items}{}![a](x.png)\n",
        "  ".repeat(300),
    ));
    let embed = body.lines().find(|line| line.contains("![[")).unwrap();
    assert_eq!(embed.len() - embed.trim_start().len(), 256);
}

// Wider than a format width can be.
#[test]
fn an_image_in_a_very_deep_list_item_is_imported() {
    let page = format!("# Home\n\n{}- See ![a](x.png)\n", " ".repeat(70_000));
    assert!(body_with_a_picture(&page).contains("![["));
}

#[test]
fn many_images_on_a_deep_line_do_not_multiply_the_page() {
    let page = format!(
        "# Home\n\n{}- See {}\n",
        " ".repeat(60_000),
        "![a](x.png)".repeat(200),
    );
    let body = body_with_a_picture(&page);
    assert!(
        body.len() < page.len() * 2,
        "{} from {}",
        body.len(),
        page.len(),
    );
}

#[test]
fn an_image_below_a_list_items_line_stays_in_the_list() {
    let body = body_with_a_picture(
        "# Home\n\n- Steps\n    \n    ![a](x.png)\n    \n    - First\n    - Second\n",
    );
    assert_reads_well(&body);
}

#[test]
fn an_image_in_a_list_items_line_keeps_the_items_below_it_a_list() {
    for item in ["- See ", "10. See ", "- [ ] See ", "- ", "1. ", "- [x] "] {
        let body = body_with_a_picture(&format!(
            "# Home\n\n{item}![a](x.png)\n    - First\n    - Second\n"
        ));
        assert_reads_well(&body);
    }
}

#[test]
fn text_beside_an_image_in_a_nested_list_item_stays_text() {
    let body = body_with_a_picture(
        "# Home\n\n1. Outer\n    - Inner\n        \n        ![a](x.png)\n        \n        After.\n",
    );
    assert_reads_well(&body);
}

// The toggle's lines are indented as the list item's are, not as its text starts.
#[test]
fn text_beside_an_image_in_a_toggle_below_a_list_item_stays_text() {
    let body = body_with_a_picture(
        "# Home\n\n- Item\n    <details>\n    <summary>More</summary>\n        Before.\n        \n        ![a](x.png)\n        \n        After.\n    </details>\n",
    );
    assert_reads_well(&body);
    assert!(body.contains("\nBefore.\n"), "{body}");
    assert!(body.contains("\nAfter.\n"), "{body}");
}
