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
