use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use vault_core::TextExtractor;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

fn helper() -> TextExtractor {
    TextExtractor::Process(PathBuf::from(env!("CARGO_BIN_EXE_cortex-extract")))
}

fn docx(text: &str) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let document =
        format!("<w:document xmlns:w=\"w\"><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:document>");
    for (name, content) in [
        ("[Content_Types].xml", "<Types/>"),
        ("word/document.xml", &document),
    ] {
        writer
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(content.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn raw_pdf(objects: &[&str]) -> Vec<u8> {
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", index + 1).as_bytes());
    }
    let xref = pdf.len();
    let size = objects.len() + 1;
    pdf.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for offset in offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    pdf
}

#[test]
fn helper_returns_the_text() {
    assert_eq!(
        helper().extract(&docx("Quarterly plan")).as_deref(),
        Some("Quarterly plan\n")
    );
}

#[test]
fn files_without_text_yield_nothing() {
    assert_eq!(helper().extract(b"plain bytes"), None);
    assert_eq!(TextExtractor::Disabled.extract(&docx("Hidden")), None);
}

#[test]
fn a_missing_helper_yields_nothing() {
    let missing = TextExtractor::Process(PathBuf::from("/nonexistent/cortex-extract"));
    assert_eq!(missing.extract(&docx("Text")), None);
}

// The parser follows parents without end: in a release build it would run until stopped.
#[test]
fn a_page_that_is_its_own_parent_yields_nothing_at_once() {
    let cyclic = raw_pdf(&[
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 /Parent 2 0 R >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>",
        "<< /Length 23 >>\nstream\nBT /F1 12 Tf (x) Tj ET\nendstream",
    ]);
    let started = Instant::now();
    assert_eq!(helper().extract(&cyclic), None);
    assert!(started.elapsed() < Duration::from_secs(60));
}

// Drawings that draw each other overflow the parser's stack; only the helper dies.
#[test]
fn a_parser_crash_stays_in_the_helper() {
    let nested = raw_pdf(&[
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /XObject << /X 5 0 R >> >> >>",
        "<< /Length 5 >>\nstream\n/X Do\nendstream",
        "<< /Type /XObject /Subtype /Form /BBox [0 0 9 9] /Resources << /XObject << /X 5 0 R >> >> /Length 5 >>\nstream\n/X Do\nendstream",
    ]);
    let started = Instant::now();
    assert_eq!(helper().extract(&nested), None);
    assert!(started.elapsed() < Duration::from_secs(60));
}
