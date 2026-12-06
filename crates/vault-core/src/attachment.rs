use std::io::Cursor;
use std::path::Path;

use zip::ZipArchive;

pub const MAX_ATTACHMENT_BYTES: usize = 100 * 1024 * 1024;
// Hex chars of the SHA-256 used as the attachment id (docs/01 §3).
pub const ID_LEN: usize = 12;
const ZIP_MAGIC: &[u8] = b"PK\x03\x04";
// Room for long XML prologs such as Illustrator's entity blocks.
const SVG_SNIFF_BYTES: usize = 64 * 1024;
const MAX_EXT_LEN: usize = 8;
const DOCX_FAMILY: &[&str] = &["docx", "docm", "dotx", "dotm"];
const XLSX_FAMILY: &[&str] = &["xlsx", "xlsm", "xltx", "xltm"];
const PPTX_FAMILY: &[&str] = &["pptx", "pptm", "potx", "potm", "ppsx", "ppsm"];
// Extensions a name may only carry when the bytes are that type.
const SNIFFED_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "svg", "pdf", "zip"];

// File type decided by magic bytes, never by the name (docs/01 §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Png,
    Jpeg,
    Gif,
    Webp,
    Svg,
    Pdf,
    Docx,
    Xlsx,
    Pptx,
    Zip,
    Other,
}

impl FileKind {
    pub fn sniff(bytes: &[u8]) -> Self {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Self::Png
        } else if bytes.starts_with(b"\xFF\xD8\xFF") {
            Self::Jpeg
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Self::Gif
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            Self::Webp
        } else if bytes.starts_with(b"%PDF-") {
            Self::Pdf
        } else if bytes.starts_with(ZIP_MAGIC) {
            zip_kind(bytes)
        } else if is_svg(bytes) {
            Self::Svg
        } else {
            Self::Other
        }
    }

    // Kinds the editor shows as pictures, and so the only ones a cover may be.
    pub fn is_image(self) -> bool {
        matches!(
            self,
            Self::Png | Self::Jpeg | Self::Gif | Self::Webp | Self::Svg
        )
    }

    // Stored extension; a name may pick a variant of the sniffed family.
    // - Office kinds keep `xlsm`, `docm`, `ppsx` and similar variants.
    // - Zip and Other keep any safe extension no sniffed type claims.
    pub fn extension(self, name: Option<&str>) -> String {
        let named = name_extension(name);
        let (default, family): (&str, &[&str]) = match self {
            Self::Png => ("png", &[]),
            Self::Jpeg => ("jpg", &[]),
            Self::Gif => ("gif", &[]),
            Self::Webp => ("webp", &[]),
            Self::Svg => ("svg", &[]),
            Self::Pdf => ("pdf", &[]),
            Self::Docx => ("docx", DOCX_FAMILY),
            Self::Xlsx => ("xlsx", XLSX_FAMILY),
            Self::Pptx => ("pptx", PPTX_FAMILY),
            Self::Zip => return unclaimed(named).unwrap_or_else(|| "zip".to_owned()),
            Self::Other => return unclaimed(named).unwrap_or_else(|| "bin".to_owned()),
        };
        named
            .filter(|ext| family.contains(&ext.as_str()))
            .unwrap_or_else(|| default.to_owned())
    }
}

// The `![[file|Name]]` block; pasted files without a name get no alias.
pub fn embed_line(file: &str, name: Option<&str>) -> String {
    match name.map(display_name).filter(|name| !name.is_empty()) {
        Some(name) => format!("![[{file}|{name}]]"),
        None => format!("![[{file}]]"),
    }
}

// Office files are ZIPs with these parts at the archive root.
fn zip_kind(bytes: &[u8]) -> FileKind {
    let Ok(archive) = ZipArchive::new(Cursor::new(bytes)) else {
        return FileKind::Zip;
    };
    let has = |name| archive.index_for_name(name).is_some();
    if !has("[Content_Types].xml") {
        FileKind::Zip
    } else if has("word/document.xml") {
        FileKind::Docx
    } else if has("xl/workbook.xml") {
        FileKind::Xlsx
    } else if has("ppt/presentation.xml") {
        FileKind::Pptx
    } else {
        FileKind::Zip
    }
}

// SVG is text whose root element, after any prolog, is `<svg`.
fn is_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(SVG_SNIFF_BYTES)];
    let Some(text) = utf8_prefix(head) else {
        return false;
    };
    let mut rest = text.trim_start_matches('\u{feff}');
    loop {
        rest = rest.trim_start();
        let prolog_end = if rest.starts_with("<?") {
            rest.find("?>").map(|end| end + 2)
        } else if rest.starts_with("<!--") {
            rest.find("-->").map(|end| end + 3)
        } else if rest
            .get(..9)
            .is_some_and(|tag| tag.eq_ignore_ascii_case("<!doctype"))
        {
            doctype_end(rest)
        } else {
            break;
        };
        match prolog_end {
            Some(end) => rest = &rest[end..],
            None => return false,
        }
    }
    rest.strip_prefix("<svg").is_some_and(|after| {
        after.starts_with(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
    })
}

// End of a doctype, skipping its quoted strings and `[...]` internal subset.
fn doctype_end(text: &str) -> Option<usize> {
    let (mut depth, mut quote) = (0usize, None);
    for (index, c) in text.char_indices() {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '[') => depth += 1,
            (None, ']') => depth = depth.saturating_sub(1),
            (None, '>') if depth == 0 => return Some(index + 1),
            _ => {}
        }
    }
    None
}

// Valid UTF-8 prefix, tolerating a character cut off at the sniff boundary.
fn utf8_prefix(bytes: &[u8]) -> Option<&str> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(text),
        Err(error) if error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).ok()
        }
        Err(_) => None,
    }
}

// The name's extension, lowercased, if short, non-empty and alphanumeric.
fn name_extension(name: Option<&str>) -> Option<String> {
    name.and_then(|name| Path::new(name).extension()?.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|ext| !ext.is_empty() && ext.len() <= MAX_EXT_LEN)
        .filter(|ext| ext.chars().all(|c| c.is_ascii_alphanumeric()))
}

// Drops an extension that claims a sniffed type the bytes are not.
fn unclaimed(ext: Option<String>) -> Option<String> {
    let claimed = |ext: &String| {
        SNIFFED_EXTS
            .iter()
            .chain(DOCX_FAMILY)
            .chain(XLSX_FAMILY)
            .chain(PPTX_FAMILY)
            .any(|known| known == ext)
    };
    ext.filter(|ext| !claimed(ext))
}

// Alias text that cannot break out of `![[...|...]]`, span lines or reorder.
fn display_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|&c| !is_invisible_format(c) && !matches!(c, '[' | ']' | '|'))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

// Bidi overrides and zero-width marks can fake a shown extension.
fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}',
    )
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use super::*;

    fn zip_with(entries: &[&str]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for entry in entries {
            writer.start_file(*entry, options).unwrap();
            writer.write_all(b"x").unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn sniffs_each_kind_from_magic_bytes() {
        let cases: [(&[u8], FileKind); 9] = [
            (b"\x89PNG\r\n\x1a\nrest", FileKind::Png),
            (b"\xFF\xD8\xFF\xE0rest", FileKind::Jpeg),
            (b"GIF89a...", FileKind::Gif),
            (b"RIFF\0\0\0\0WEBPVP8 ", FileKind::Webp),
            (b"%PDF-1.7\n", FileKind::Pdf),
            (
                b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
                FileKind::Svg,
            ),
            (b"<html><body/></html>", FileKind::Other),
            (b"PK\x03\x04truncated", FileKind::Zip),
            (b"", FileKind::Other),
        ];
        for (bytes, kind) in cases {
            assert_eq!(FileKind::sniff(bytes), kind, "{bytes:?}");
        }
    }

    #[test]
    fn sniffs_office_files_by_root_parts() {
        let types = "[Content_Types].xml";
        let cases = [
            (vec![types, "word/document.xml"], FileKind::Docx),
            (vec![types, "xl/workbook.xml"], FileKind::Xlsx),
            (vec![types, "ppt/presentation.xml"], FileKind::Pptx),
            (vec![types], FileKind::Zip),
            (vec!["word/document.xml"], FileKind::Zip),
            (
                vec!["report/[Content_Types].xml", "report/word/document.xml"],
                FileKind::Zip,
            ),
        ];
        for (entries, kind) in cases {
            assert_eq!(FileKind::sniff(&zip_with(&entries)), kind, "{entries:?}");
        }
    }

    #[test]
    fn svg_root_may_follow_a_prolog() {
        let cases: [&[u8]; 4] = [
            b"\xEF\xBB\xBF<?xml version=\"1.0\"?>\n<svg/>",
            b"<!-- logo --><svg>",
            b"<!doctype svg><svg\n>",
            b"<?xml version=\"1.0\"?><!DOCTYPE svg [<!ENTITY ns \"a>b\">]><svg>",
        ];
        for bytes in cases {
            assert_eq!(FileKind::sniff(bytes), FileKind::Svg, "{bytes:?}");
        }
    }

    #[test]
    fn documents_mentioning_svg_are_not_svg() {
        let cases: [&[u8]; 4] = [
            b"<?xml version=\"1.0\"?>\n<html><script>x()</script><svg/></html>",
            b"<!-- saved --><html><body><svg></svg></body></html>",
            b"<svgx/>",
            b"<!-- unclosed comment <svg>",
        ];
        for bytes in cases {
            assert_eq!(FileKind::sniff(bytes), FileKind::Other, "{bytes:?}");
        }
    }

    #[test]
    fn svg_after_a_long_prolog_is_still_svg() {
        let mut bytes = format!("<!--{}-->", "x".repeat(2000)).into_bytes();
        bytes.extend_from_slice(b"<svg/>");
        assert_eq!(FileKind::sniff(&bytes), FileKind::Svg);
    }

    #[test]
    fn svg_sniff_survives_a_character_cut_at_the_boundary() {
        let mut bytes = b"<svg>".to_vec();
        bytes.resize(SVG_SNIFF_BYTES - 1, b' ');
        bytes.extend_from_slice("é".as_bytes());
        assert_eq!(FileKind::sniff(&bytes), FileKind::Svg);
    }

    #[test]
    fn extension_comes_from_the_kind_not_the_name() {
        assert_eq!(FileKind::Pdf.extension(Some("report.docx")), "pdf");
        assert_eq!(FileKind::Jpeg.extension(None), "jpg");
        assert_eq!(FileKind::Docx.extension(Some("x.xlsx")), "docx");
    }

    #[test]
    fn office_files_keep_their_family_variant() {
        assert_eq!(FileKind::Xlsx.extension(Some("Budget.XLSM")), "xlsm");
        assert_eq!(FileKind::Docx.extension(Some("letter.dotx")), "dotx");
        assert_eq!(FileKind::Pptx.extension(Some("show.ppsx")), "ppsx");
        assert_eq!(FileKind::Pptx.extension(None), "pptx");
    }

    #[test]
    fn zip_files_keep_an_unclaimed_extension() {
        assert_eq!(FileKind::Zip.extension(Some("book.epub")), "epub");
        assert_eq!(FileKind::Zip.extension(Some("fake.docx")), "zip");
        assert_eq!(FileKind::Zip.extension(None), "zip");
    }

    #[test]
    fn other_files_keep_a_safe_extension_from_their_name() {
        let cases = [
            (Some("notes.TXT"), "txt"),
            (Some("archive.tar.gz"), "gz"),
            (Some("fake.png"), "bin"),
            (Some("fake.xlsm"), "bin"),
            (Some("weird.e x"), "bin"),
            (Some("long.abcdefghi"), "bin"),
            (Some("notes."), "bin"),
            (Some("no-extension"), "bin"),
            (None, "bin"),
        ];
        for (name, ext) in cases {
            assert_eq!(FileKind::Other.extension(name), ext, "{name:?}");
        }
    }

    #[test]
    fn embed_line_cleans_the_display_name() {
        let cases = [
            (
                Some("Q3 Board Report.pdf"),
                "![[a.pdf|Q3 Board Report.pdf]]",
            ),
            (Some("x]]|y\n[z].pdf"), "![[a.pdf|xy z.pdf]]"),
            (Some("invoice\u{202E}fdp.exe"), "![[a.pdf|invoicefdp.exe]]"),
            (Some("[]|"), "![[a.pdf]]"),
            (None, "![[a.pdf]]"),
        ];
        for (name, line) in cases {
            assert_eq!(embed_line("a.pdf", name), line, "{name:?}");
        }
    }
}
