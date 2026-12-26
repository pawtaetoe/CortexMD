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
