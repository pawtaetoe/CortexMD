use std::collections::HashSet;
use std::io::{Cursor, Read};
use std::panic;

use pdf_extract::{Document, Object, ObjectId, PlainTextOutput, output_doc_page};
use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;
use zip::ZipArchive;

use crate::attachments::attachment::FileKind;

// Searchable text kept per attachment (docs/02 §2).
pub const MAX_TEXT_CHARS: usize = 200_000;
// Guards against ZIP bombs: total bytes inflated across all Office parts.
const MAX_INFLATED_BYTES: u64 = 256 * 1024 * 1024;

// Searchable text of a PDF or Office file; `None` for other kinds.
// Parsers may crash or hang on hostile files: run this through `TextExtractor`.
pub fn attachment_text(bytes: &[u8]) -> Option<String> {
    let text = match FileKind::sniff(bytes) {
        FileKind::Pdf => pdf_text(bytes)?,
        FileKind::Docx => office_text(bytes, |_| vec!["word/document.xml".to_owned()], &["p"])?,
        FileKind::Pptx => office_text(
            bytes,
            |archive| numbered_parts(archive, "ppt/slides/slide"),
            &["p"],
        )?,
        // Shared strings, then inline strings in sheet order.
        FileKind::Xlsx => office_text(
            bytes,
            |archive| {
                let mut parts = vec!["xl/sharedStrings.xml".to_owned()];
                parts.extend(numbered_parts(archive, "xl/worksheets/sheet"));
                parts
            },
            &["si", "is"],
        )?,
        _ => return None,
    };
    Some(capped(text))
}

// One `[page N]` marker per page; malformed PDFs yield no text.
fn pdf_text(bytes: &[u8]) -> Option<String> {
    // The PDF parser can panic on damaged files.
    panic::catch_unwind(|| {
        let mut pdf = Document::load_mem(bytes).ok()?;
        if pdf.is_encrypted() {
            pdf.decrypt("").ok()?;
        }
        end_loops(&mut pdf);
        let pages = (1..).map_while(|number| {
            let mut page = String::new();
            output_doc_page(&pdf, &mut PlainTextOutput::new(&mut page), number).ok()?;
            Some(format!("[page {number}]\n{}\n", page.trim()))
        });
        Some(pages.collect())
    })
    .ok()?
}

// Takes the last parent from a page that has itself among them: the parser follows them without
// end for a size or fonts none has.
fn end_loops(pdf: &mut Document) {
    let mut ends = HashSet::new();
    let pages: Vec<ObjectId> = pdf.page_iter().collect();
    for page in pages {
        let mut above = HashSet::new();
        let mut next = page;
        while !ends.contains(&next) && above.insert(next) {
            let Ok(node) = pdf.get_dictionary_mut(next) else {
                break;
            };
            let Ok(parent) = node.get(b"Parent").and_then(Object::as_reference) else {
                break;
            };
            if above.contains(&parent) {
                node.remove(b"Parent");
                break;
            }
            next = parent;
        }
        ends.extend(above);
    }
}

type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

// Text of the listed XML parts, one line per block element.
fn office_text(
    bytes: &[u8],
    parts: impl Fn(&Archive) -> Vec<String>,
    blocks: &[&str],
) -> Option<String> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut text = String::new();
    let mut budget = MAX_INFLATED_BYTES;
    for part in parts(&archive) {
        let Ok(file) = archive.by_name(&part) else {
            continue;
        };
        let mut raw = Vec::new();
        // A cut part keeps the text read so far; the parser stops at the break.
        let _ = file.take(budget).read_to_end(&mut raw);
        budget -= raw.len() as u64;
        xml_text(&decode(&raw), blocks, &mut text);
        // Each char is at most 4 bytes, so this is past the cap.
        if budget == 0 || text.len() > MAX_TEXT_CHARS * 4 {
            break;
        }
    }
    Some(text)
}

// `<prefix>N.xml` parts in numeric order.
fn numbered_parts(archive: &Archive, prefix: &str) -> Vec<String> {
    let mut parts: Vec<(u32, String)> = archive
        .file_names()
        .filter_map(|name| {
            let name = name.ok()?;
            let number = name
                .strip_prefix(prefix)?
                .strip_suffix(".xml")?
                .parse()
                .ok()?;
            Some((number, name.into_owned()))
        })
        .collect();
    parts.sort();
    parts.into_iter().map(|(_, name)| name).collect()
}

// UTF-16 parts by their byte order mark, anything else as UTF-8, lossily.
fn decode(raw: &[u8]) -> String {
    let utf16 = |to_unit: fn([u8; 2]) -> u16| {
        let units = raw[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| to_unit(*pair));
        char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    };
    match raw {
        [0xFF, 0xFE, ..] => utf16(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => utf16(u16::from_be_bytes),
        _ => String::from_utf8_lossy(raw).into_owned(),
    }
}

// Appends text inside `<t>` elements, ending a line at each closing block.
fn xml_text(xml: &str, blocks: &[&str], out: &mut String) {
    let mut reader = Reader::from_str(xml);
    let mut in_text = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) if tag.local_name().as_ref() == "t" => in_text = true,
            Ok(Event::End(tag)) => match tag.local_name().as_ref() {
                "t" => in_text = false,
                name if blocks.contains(&name) => out.push('\n'),
                _ => {}
            },
            // Tabs and line breaks separate words that would otherwise merge.
            Ok(Event::Empty(tag)) => match tag.local_name().as_ref() {
                "tab" => out.push('\t'),
                "br" | "cr" => out.push('\n'),
                _ => {}
            },
            Ok(Event::Text(text)) if in_text => out.push_str(&text.xml10_content()),
            Ok(Event::CData(data)) if in_text => out.push_str(&data.into_inner()),
            Ok(Event::GeneralRef(entity)) if in_text => {
                if let Ok(Some(c)) = entity.resolve_char_ref() {
                    out.push(c);
                } else if let Some(resolved) = resolve_predefined_entity(&entity) {
                    out.push_str(resolved);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
}

fn capped(text: String) -> String {
    match text.char_indices().nth(MAX_TEXT_CHARS) {
        Some((end, _)) => text[..end].to_owned(),
        None => text,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use super::*;

    pub(crate) fn zip_parts(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, content) in parts {
            writer.start_file(*name, options).unwrap();
            writer.write_all(content.as_bytes()).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    // A minimal one-font PDF with one text line per page.
    pub(crate) fn pdf_with_pages(pages: &[&str]) -> Vec<u8> {
        let page_ids: Vec<usize> = (0..pages.len()).map(|i| 4 + 2 * i).collect();
        let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            format!(
                "<< /Type /Pages /Kids [{}] /Count {} >>",
                kids.join(" "),
                pages.len()
            ),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                .to_owned(),
        ];
        for (index, text) in pages.iter().enumerate() {
            let content = format!("BT /F1 12 Tf 72 720 Td ({text}) Tj ET");
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
                page_ids[index] + 1,
            ));
            objects.push(format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            ));
        }
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", index + 1).as_bytes());
        }
        let xref = pdf.len();
        pdf.extend_from_slice(
            format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
        );
        for offset in offsets {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1,
            )
            .as_bytes(),
        );
        pdf
    }

    const TYPES: (&str, &str) = ("[Content_Types].xml", "<Types/>");

    #[test]
    fn pdf_text_keeps_page_markers() {
        let text =
            attachment_text(&pdf_with_pages(&["Quarterly revenue", "Board approval"])).unwrap();
        let first = text.find("[page 1]").unwrap();
        let second = text.find("[page 2]").unwrap();
        assert!(first < text.find("Quarterly revenue").unwrap());
        assert!(second > text.find("Quarterly revenue").unwrap());
        assert!(text[second..].contains("Board approval"));
    }

    #[test]
    fn damaged_pdf_yields_no_text() {
        assert_eq!(attachment_text(b"%PDF-1.7\nnot really a pdf"), None);
    }

    #[test]
    fn docx_text_has_one_line_per_paragraph() {
        let document = "<w:document xmlns:w=\"w\"><w:body>\
            <w:p><w:r><w:t>Hello </w:t></w:r><w:r><w:t>world</w:t></w:r></w:p>\
            <w:p><w:r><w:t>R&amp;D &#169; 2026</w:t></w:r></w:p>\
            <w:p><w:r><w:instrText>HIDDEN</w:instrText></w:r></w:p>\
            </w:body></w:document>";
        let bytes = zip_parts(&[TYPES, ("word/document.xml", document)]);
        assert_eq!(
            attachment_text(&bytes).unwrap(),
            "Hello world\nR&D © 2026\n\n"
        );
    }

    #[test]
    fn pptx_text_follows_slide_order() {
        let slide = |text: &str| {
            format!("<p:sld xmlns:a=\"a\"><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:sld>")
        };
        let (one, two, ten) = (slide("One"), slide("Two"), slide("Ten"));
        let bytes = zip_parts(&[
            TYPES,
            ("ppt/presentation.xml", "<p:presentation/>"),
            ("ppt/slides/slide10.xml", &ten),
            ("ppt/slides/slide2.xml", &two),
            ("ppt/slides/slide1.xml", &one),
        ]);
        assert_eq!(attachment_text(&bytes).unwrap(), "One\nTwo\nTen\n");
    }

    #[test]
    fn xlsx_text_comes_from_shared_strings() {
        let strings =
            "<sst><si><t>Revenue</t></si><si><r><t>Cost</t></r><r><t>s</t></r></si></sst>";
        let bytes = zip_parts(&[
            TYPES,
            ("xl/workbook.xml", "<workbook/>"),
            ("xl/sharedStrings.xml", strings),
        ]);
        assert_eq!(attachment_text(&bytes).unwrap(), "Revenue\nCosts\n");
    }

    fn docx(document: &[u8]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default();
        for (name, content) in [
            (TYPES.0, TYPES.1.as_bytes()),
            ("word/document.xml", document),
        ] {
            writer.start_file(name, options).unwrap();
            writer.write_all(content).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn tabs_breaks_and_cdata_keep_words_apart() {
        let document = "<w:document xmlns:w=\"w\"><w:body><w:p><w:r>\
            <w:t>Name</w:t><w:tab/><w:t>Value</w:t><w:br/><w:t>Next</w:t>\
            </w:r></w:p><w:p><w:r><w:t><![CDATA[R&D <draft>]]></w:t></w:r></w:p></w:body></w:document>";
        assert_eq!(
            attachment_text(&docx(document.as_bytes())).unwrap(),
            "Name\tValue\nNext\nR&D <draft>\n"
        );
    }

    #[test]
    fn utf16_and_invalid_utf8_parts_still_yield_text() {
        let xml = "<w:document xmlns:w=\"w\"><w:p><w:r><w:t>Sixteen</w:t></w:r></w:p></w:document>";
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(attachment_text(&docx(&utf16)).unwrap(), "Sixteen\n");

        let mut broken = b"<w:document xmlns:w=\"w\"><w:p><w:r><w:t>Kept \xC3".to_vec();
        broken.extend_from_slice(b"</w:t></w:r></w:p></w:document>");
        assert_eq!(attachment_text(&docx(&broken)).unwrap(), "Kept \u{FFFD}\n");
    }

    #[test]
    fn xlsx_text_includes_inline_strings_in_sheet_order() {
        let sheet = |text: &str| {
            format!(
                "<worksheet><sheetData><row><c t=\"inlineStr\"><is><t>{text}</t></is></c><c><v>42</v></c></row></sheetData></worksheet>"
            )
        };
        let (two, ten) = (sheet("Second"), sheet("Tenth"));
        let bytes = zip_parts(&[
            TYPES,
            ("xl/workbook.xml", "<workbook/>"),
            ("xl/worksheets/sheet10.xml", &ten),
            ("xl/worksheets/sheet2.xml", &two),
        ]);
        assert_eq!(attachment_text(&bytes).unwrap(), "Second\nTenth\n");
    }

    #[test]
    fn other_kinds_have_no_text() {
        assert_eq!(attachment_text(b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(attachment_text(&zip_parts(&[("a.txt", "text")])), None);
        assert_eq!(attachment_text(b"plain"), None);
    }

    #[test]
    fn text_is_capped_on_a_char_boundary() {
        let long = "é".repeat(MAX_TEXT_CHARS + 5);
        assert_eq!(capped(long).chars().count(), MAX_TEXT_CHARS);

        let exact = "é".repeat(MAX_TEXT_CHARS);
        assert_eq!(capped(exact.clone()), exact);
    }
}
