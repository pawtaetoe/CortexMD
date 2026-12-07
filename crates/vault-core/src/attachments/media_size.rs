use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::Event;
use serde::Serialize;

use crate::attachments::attachment::FileKind;

// Bytes read to tell the file's kind and find a JPEG's orientation, which sits near the start.
const HEAD_BYTES: u64 = 64 * 1024;
// SVGs are text; one bigger than this is not drawn with a size up front.
const MAX_SVG_BYTES: u64 = 4 * 1024 * 1024;
// Biggest PDF read to find its first page's size before the preview loads.
const MAX_PDF_PROBE_BYTES: u64 = 8 * 1024 * 1024;

// The shape an image or a PDF's first page is shown at, as the webview will draw it, so its
// preview can keep that space before it loads (docs/03 §4).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct MediaSize {
    pub width: f64,
    pub height: f64,
}

impl MediaSize {
    fn new(width: f64, height: f64) -> Option<Self> {
        let usable = |side: f64| side.is_finite() && side > 0.0;
        (usable(width) && usable(height)).then_some(Self { width, height })
    }

    fn turned(self, quarter_turn: bool) -> Self {
        if quarter_turn {
            Self {
                width: self.height,
                height: self.width,
            }
        } else {
            self
        }
    }
}

// The size of the image or PDF at `file`; None for other files, or when it cannot be read.
pub fn media_size(file: &Path) -> Option<MediaSize> {
    let mut head = Vec::new();
    File::open(file)
        .ok()?
        .take(HEAD_BYTES)
        .read_to_end(&mut head)
        .ok()?;
    match FileKind::sniff(&head) {
        FileKind::Png | FileKind::Gif | FileKind::Webp => raster_size(file),
        // Browsers draw a JPEG upright by its EXIF orientation.
        FileKind::Jpeg => Some(raster_size(file)?.turned(jpeg_quarter_turn(&head))),
        FileKind::Svg => svg_size(file),
        // A PDF is parsed whole, so a big one is left to pdf.js, which sizes it as it loads.
        FileKind::Pdf if fs::metadata(file).ok()?.len() <= MAX_PDF_PROBE_BYTES => {
            pdf_page_size(file)
        }
        _ => None,
    }
}

fn raster_size(file: &Path) -> Option<MediaSize> {
    let size = imagesize::size(file).ok()?;
    MediaSize::new(size.width as f64, size.height as f64)
}

// Whether the JPEG's EXIF orientation (5–8) turns it a quarter, swapping width and height.
fn jpeg_quarter_turn(head: &[u8]) -> bool {
    exif_orientation(head).is_some_and(|orientation| (5..=8).contains(&orientation))
}

// The orientation tag from the APP1 Exif segment, before the image data starts.
fn exif_orientation(head: &[u8]) -> Option<u16> {
    let mut at = 2;
    while at + 4 <= head.len() && head[at] == 0xFF {
        let marker = head[at + 1];
        // Start of scan: the image data, with no more headers after it.
        if marker == 0xDA {
            return None;
        }
        let length = u16::from_be_bytes([head[at + 2], head[at + 3]]) as usize;
        // A segment running past what was read is cut short; the tag is near its start.
        // A length below 2 is malformed, and the empty range ends the search.
        let segment = head.get(at + 4..(at + 2 + length).min(head.len()))?;
        if marker == 0xE1 && segment.starts_with(b"Exif\0\0") {
            return tiff_orientation(&segment[6..]);
        }
        at += 2 + length;
    }
    None
}

// Tag 0x0112 in the first IFD of a TIFF block, in either byte order.
fn tiff_orientation(tiff: &[u8]) -> Option<u16> {
    let big_endian = match tiff.get(0..2)? {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let u16_at = |at: usize| {
        let bytes = [*tiff.get(at)?, *tiff.get(at + 1)?];
        Some(if big_endian {
            u16::from_be_bytes(bytes)
        } else {
            u16::from_le_bytes(bytes)
        })
    };
    let u32_at = |at: usize| {
        let bytes: [u8; 4] = tiff.get(at..at + 4)?.try_into().ok()?;
        Some(if big_endian {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        })
    };
    let ifd = u32_at(4)? as usize;
    let entries = u16_at(ifd)? as usize;
    (0..entries)
        .map(|index| ifd + 2 + index * 12)
        .find(|&entry| u16_at(entry) == Some(0x0112))
        .and_then(|entry| u16_at(entry + 8))
}

// The root `<svg>`'s absolute width and height; one of them with the viewBox's shape gives
// the other. None otherwise, as the browser then sizes it by the page.
fn svg_size(file: &Path) -> Option<MediaSize> {
    let mut text = String::new();
    File::open(file)
        .ok()?
        .take(MAX_SVG_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    let mut reader = Reader::from_str(&text);
    loop {
        match reader.read_event().ok()? {
            Event::Start(element) | Event::Empty(element)
                if element.local_name().as_ref() == "svg" =>
            {
                let attribute = |name: &str| {
                    element
                        .attributes()
                        .flatten()
                        .find(|attribute| attribute.key.local_name().as_ref() == name)
                        .map(|attribute| attribute.value.into_owned())
                };
                let length = |name: &str| attribute(name).and_then(|value| svg_length(&value));
                // The viewBox gives only a shape; its numbers are not a size.
                let ratio = attribute("viewBox").and_then(|value| view_box_ratio(&value));
                return match (length("width"), length("height"), ratio) {
                    (Some(width), Some(height), _) => MediaSize::new(width, height),
                    (Some(width), None, Some(ratio)) => MediaSize::new(width, width / ratio),
                    (None, Some(height), Some(ratio)) => MediaSize::new(height * ratio, height),
                    // Sized by the page instead, as browsers do.
                    _ => None,
                };
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

// Width over height of a `viewBox="x y width height"`.
fn view_box_ratio(value: &str) -> Option<f64> {
    let numbers: Vec<f64> = value
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    match numbers[..] {
        [_, _, width, height] => MediaSize::new(width, height).map(|size| size.width / size.height),
        _ => None,
    }
}

// An absolute SVG length in CSS pixels; percentages and font-relative units have no size.
fn svg_length(value: &str) -> Option<f64> {
    let value = value.trim();
    let split = value
        .find(|c: char| c.is_ascii_alphabetic() || c == '%')
        .unwrap_or(value.len());
    let (number, unit) = value.split_at(split);
    let pixels_per_unit = match unit {
        "" | "px" => 1.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        _ => return None,
    };
    Some(number.trim().parse::<f64>().ok()? * pixels_per_unit)
}

// Page 1 as pdf.js shows it (its `Page.view` and `rotate`): the crop box clipped to the media
// box, else the media box, else US Letter; turned by a rotation in quarter turns. Each can be
// inherited from the page tree.
fn pdf_page_size(file: &Path) -> Option<MediaSize> {
    let document = pdf_extract::Document::load(file).ok()?;
    let page = *document.get_pages().get(&1)?;
    let inherited = |key: &[u8]| {
        let mut id = page;
        // Bounded, in case a malformed tree loops.
        for _ in 0..32 {
            let node = document.get_dictionary(id).ok()?;
            if let Ok(value) = node.get(key) {
                return document
                    .dereference(value)
                    .ok()
                    .map(|(_, value)| value.clone());
            }
            id = node.get(b"Parent").ok()?.as_reference().ok()?;
        }
        None
    };
    // A box as [left, bottom, right, top], whichever corners it was written with.
    let rectangle = |key: &[u8]| {
        let corners = inherited(key)?
            .as_array()
            .ok()?
            .iter()
            .map(|corner| corner.as_float().ok().map(f64::from))
            .collect::<Option<Vec<_>>>()?;
        match corners[..] {
            [x1, y1, x2, y2] => Some([x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)]),
            _ => None,
        }
    };
    let media = rectangle(b"MediaBox").unwrap_or([0.0, 0.0, 612.0, 792.0]);
    let view = rectangle(b"CropBox")
        .map(|crop| {
            [
                crop[0].max(media[0]),
                crop[1].max(media[1]),
                crop[2].min(media[2]),
                crop[3].min(media[3]),
            ]
        })
        .filter(|clipped| clipped[2] > clipped[0] && clipped[3] > clipped[1])
        .unwrap_or(media);
    let size = MediaSize::new(view[2] - view[0], view[3] - view[1])?;
    // A rotation that is not whole quarter turns counts as none.
    let rotation = inherited(b"Rotate")
        .and_then(|value| value.as_float().ok())
        .filter(|degrees| degrees % 90.0 == 0.0)
        .unwrap_or(0.0);
    Some(size.turned(rotation.rem_euclid(180.0) == 90.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdf_extract::{Document, Object, dictionary};
    use std::fs;

    fn write(dir: &Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let file = dir.join(name);
        fs::write(&file, bytes).unwrap();
        file
    }

    fn size(width: f64, height: f64) -> Option<MediaSize> {
        Some(MediaSize { width, height })
    }

    // A 1×1 PNG header claiming `width`×`height`; only the header is read.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        bytes
    }

    // A JPEG with an Exif orientation tag, then a frame header of `width`×`height`.
    fn jpeg(width: u16, height: u16, orientation: u16) -> Vec<u8> {
        let mut tiff = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
        tiff.extend(orientation.to_be_bytes());
        tiff.extend([0, 0, 0, 0, 0, 0]);
        let mut exif = b"Exif\0\0".to_vec();
        exif.extend(tiff);
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE1];
        bytes.extend(((exif.len() + 2) as u16).to_be_bytes());
        bytes.extend(exif);
        bytes.extend([0xFF, 0xC0, 0, 17, 8]);
        bytes.extend(height.to_be_bytes());
        bytes.extend(width.to_be_bytes());
        bytes.extend([3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
        bytes.extend([0xFF, 0xD9]);
        bytes
    }

    // A one-page PDF whose page tree sets `tree` and whose page sets `page`.
    fn pdf(tree: Vec<(&str, Object)>, page: Vec<(&str, Object)>) -> Vec<u8> {
        let mut document = Document::with_version("1.5");
        let pages = document.new_object_id();
        let mut page_dictionary = dictionary! { "Type" => "Page", "Parent" => pages };
        for (key, value) in page {
            page_dictionary.set(key, value);
        }
        let page = document.add_object(page_dictionary);
        let mut tree_dictionary =
            dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 };
        for (key, value) in tree {
            tree_dictionary.set(key, value);
        }
        document
            .objects
            .insert(pages, Object::Dictionary(tree_dictionary));
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        document.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }

    fn rect(corners: [f32; 4]) -> Object {
        Object::Array(corners.into_iter().map(Object::Real).collect())
    }

    #[test]
    fn raster_images_report_their_pixel_size() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(dir.path(), "a.png", &png(1200, 700));
        assert_eq!(media_size(&file), size(1200.0, 700.0));
    }

    #[test]
    fn a_jpeg_turned_by_its_exif_orientation_reports_the_upright_size() {
        let dir = tempfile::tempdir().unwrap();
        let upright = write(dir.path(), "a.jpg", &jpeg(4000, 3000, 1));
        assert_eq!(media_size(&upright), size(4000.0, 3000.0));
        let turned = write(dir.path(), "b.jpg", &jpeg(4000, 3000, 6));
        assert_eq!(media_size(&turned), size(3000.0, 4000.0));
    }

    #[test]
    fn svgs_use_absolute_sizes_and_the_view_box_only_for_shape() {
        let dir = tempfile::tempdir().unwrap();
        let cases = [
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="600" viewBox="0 0 24 12"/>"#,
                size(600.0, 300.0),
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" height="30" viewBox="0,0,40,30"/>"#,
                size(40.0, 30.0),
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="150"/>"#,
                size(300.0, 150.0),
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="1in" height="48pt"/>"#,
                size(96.0, 64.0),
            ),
            (
                // A viewBox alone is only a shape; the browser sizes it by the page.
                r#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="100%" viewBox="0 0 40, 30"></svg>"#,
                None,
            ),
            (
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="10em" height="5em"/>"#,
                None,
            ),
        ];
        for (index, (text, expected)) in cases.into_iter().enumerate() {
            let file = write(dir.path(), &format!("{index}.svg"), text.as_bytes());
            assert_eq!(media_size(&file), expected, "{text}");
        }
    }

    #[test]
    fn a_pdf_reports_its_first_page_as_shown() {
        let dir = tempfile::tempdir().unwrap();
        let a4 = rect([0.0, 0.0, 595.0, 842.0]);
        let plain = write(
            dir.path(),
            "a.pdf",
            &pdf(vec![], vec![("MediaBox", a4.clone())]),
        );
        assert_eq!(media_size(&plain), size(595.0, 842.0));

        // Inherited from the page tree, cropped, and turned a quarter.
        let turned = pdf(
            vec![("MediaBox", a4), ("Rotate", Object::Integer(90))],
            vec![("CropBox", rect([10.0, 10.0, 510.0, 310.0]))],
        );
        let file = write(dir.path(), "b.pdf", &turned);
        assert_eq!(media_size(&file), size(300.0, 500.0));
    }

    #[test]
    fn a_pdf_page_follows_pdf_js_for_odd_boxes_and_rotations() {
        let dir = tempfile::tempdir().unwrap();
        let a4 = || rect([0.0, 0.0, 595.0, 842.0]);
        let cases = [
            // A crop box spilling past the media box is clipped to it.
            (
                vec![
                    ("MediaBox", a4()),
                    ("CropBox", rect([0.0, 0.0, 1000.0, 842.0])),
                ],
                size(595.0, 842.0),
            ),
            // One outside it entirely is ignored.
            (
                vec![
                    ("MediaBox", a4()),
                    ("CropBox", rect([700.0, 0.0, 900.0, 100.0])),
                ],
                size(595.0, 842.0),
            ),
            // Rotation written as a real number, and turned backwards.
            (
                vec![("MediaBox", a4()), ("Rotate", Object::Real(90.0))],
                size(842.0, 595.0),
            ),
            (
                vec![("MediaBox", a4()), ("Rotate", Object::Integer(-270))],
                size(842.0, 595.0),
            ),
            // Not whole quarter turns: none.
            (
                vec![("MediaBox", a4()), ("Rotate", Object::Integer(45))],
                size(595.0, 842.0),
            ),
            // No media box at all: US Letter.
            (vec![], size(612.0, 792.0)),
        ];
        for (index, (page, expected)) in cases.into_iter().enumerate() {
            let file = write(dir.path(), &format!("{index}.pdf"), &pdf(vec![], page));
            assert_eq!(media_size(&file), expected, "case {index}");
        }
    }

    #[test]
    fn a_jpeg_exif_block_longer_than_the_head_still_gives_its_orientation() {
        let mut head = jpeg(4000, 3000, 6);
        // The segment says it runs on past what was read, as a big embedded thumbnail would.
        head[4..6].copy_from_slice(&0xFFF0u16.to_be_bytes());
        assert_eq!(exif_orientation(&head), Some(6));
        // A malformed length ends the search instead of panicking.
        head[4..6].copy_from_slice(&1u16.to_be_bytes());
        assert_eq!(exif_orientation(&head), None);
    }

    #[test]
    fn a_pdf_too_big_to_parse_up_front_has_no_size() {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = pdf(vec![], vec![("MediaBox", rect([0.0, 0.0, 595.0, 842.0]))]);
        bytes.resize(MAX_PDF_PROBE_BYTES as usize + 1, b'\n');
        let file = write(dir.path(), "big.pdf", &bytes);
        assert_eq!(media_size(&file), None);
    }

    #[test]
    fn other_or_unreadable_files_have_no_size() {
        let dir = tempfile::tempdir().unwrap();
        let text = write(dir.path(), "a.txt", b"hello");
        assert_eq!(media_size(&text), None);
        let broken = write(dir.path(), "b.pdf", b"%PDF-1.4\nnot really");
        assert_eq!(media_size(&broken), None);
        assert_eq!(media_size(&dir.path().join("missing.png")), None);
    }
}
