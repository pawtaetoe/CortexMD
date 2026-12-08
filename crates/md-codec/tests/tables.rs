// The literal cases of `src/editor/__tests__/table.test.js`.

use std::time::{Duration, Instant};

use md_codec::{parse, serialize};
use serde_json::Value;

const TABLE: &str = "| a   | b   | c   |\n| --- | --- | --- |\n| 1   | 2   | 3   |\n";

fn round_trip(markdown: &str) -> String {
    serialize(&parse(markdown))
}

fn widths_of(table: &Value, row: usize) -> Vec<Value> {
    table["content"][row]["content"]
        .as_array()
        .expect("cells")
        .iter()
        .map(|cell| cell["attrs"]["colwidth"][0].clone())
        .collect()
}

fn to_json(markdown: &str) -> Value {
    serde_json::to_value(parse(markdown)).expect("document JSON")
}

#[test]
fn a_table_nobody_resized_has_no_comment() {
    assert_eq!(round_trip(TABLE), TABLE);
}

#[test]
fn widths_come_from_the_comment_for_every_row() {
    let doc = to_json(&format!("<!-- column-widths: 160 - 240 -->\n{TABLE}"));
    assert_eq!(doc["content"].as_array().map(Vec::len), Some(1));
    let expected = vec![Value::from(160), Value::Null, Value::from(240)];
    assert_eq!(widths_of(&doc["content"][0], 0), expected);
    assert_eq!(widths_of(&doc["content"][0], 1), expected);
}

#[test]
fn widths_round_trip_byte_for_byte() {
    let markdown = format!("Intro\n\n<!-- column-widths: 160 - 240 -->\n{TABLE}\nAfter\n");
    assert_eq!(round_trip(&markdown), markdown);
}

#[test]
fn widths_are_written_once_a_column_has_one() {
    let mut doc = to_json(TABLE);
    for row in doc["content"][0]["content"].as_array_mut().expect("rows") {
        row["content"][1]["attrs"] = serde_json::json!({ "colwidth": [199.6] });
    }
    let markdown = md_codec::serialize_json(&doc.to_string()).expect("valid JSON");
    assert_eq!(
        markdown,
        format!("<!-- column-widths: - 200 - -->\n{TABLE}")
    );
}

// The fastest of five parses, so a busy machine's pauses don't count.
fn fastest_parse(markdown: &str) -> Duration {
    (0..5)
        .map(|_| {
            let started = Instant::now();
            to_json(markdown);
            started.elapsed()
        })
        .min()
        .expect("five runs")
}

#[test]
fn widths_parse_quickly_however_many_tables_have_them() {
    let tables = 100;
    let marked = vec![format!("<!-- column-widths: 160 - 240 -->\n{TABLE}"); tables].join("\n");
    let plain = vec![TABLE; tables].join("\n");
    let doc = to_json(&marked);
    assert_eq!(doc["content"].as_array().map(Vec::len), Some(tables));
    assert_eq!(
        widths_of(&doc["content"][tables - 1], 0),
        vec![Value::from(160), Value::Null, Value::from(240)]
    );
    // Against the same tables without widths, on the same machine and load: a scan per
    // table keeps within a few times that, where a scan per pair of tables would be ~100×.
    let (with, without) = (fastest_parse(&marked), fastest_parse(&plain));
    assert!(
        with <= without * 8 + Duration::from_millis(25),
        "{with:?} with widths, {without:?} without"
    );
}

#[test]
fn a_comment_with_no_table_below_stays_as_it_was() {
    let doc = to_json("<!-- column-widths: 160 -->\n\nText\n");
    let types: Vec<&str> = doc["content"]
        .as_array()
        .expect("content")
        .iter()
        .filter_map(|n| n["type"].as_str())
        .collect();
    assert!(!types.contains(&"table"));
}
