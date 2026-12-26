use std::fs::File;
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

// The shape an image is shown at, as the webview will draw it, so its preview can keep that
// space before it loads (docs/03 §4).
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

// The size of the image at `file`; None for other files, or when it cannot be read.
// PDFs aren't measured: parsing one can unpack far more than the file holds.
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
        FileKind::Other if head.starts_with(b"BM") => bmp_size(&head),
        _ => None,
    }
}

fn raster_size(file: &Path) -> Option<MediaSize> {
    let size = imagesize::size(file).ok()?;
    MediaSize::new(size.width as f64, size.height as f64)
}

// Read here, as `imagesize` misreads old short headers and rows that run down.
fn bmp_size(head: &[u8]) -> Option<MediaSize> {
    let four_at = |at: usize| <[u8; 4]>::try_from(head.get(at..at + 4)?).ok();
    let short_header = u32::from_le_bytes(four_at(14)?) == 12;
    let first = four_at(18)?;
    if short_header {
        let [w0, w1, h0, h1] = first;
        let side = |bytes| u16::from_le_bytes(bytes).into();
        return MediaSize::new(side([w0, w1]), side([h0, h1]));
    }
    let width = i32::from_le_bytes(first);
    let height = i32::from_le_bytes(four_at(22)?).unsigned_abs();
    MediaSize::new(width.into(), height.into())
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

    // A BMP's headers claiming `width`×`height`, which is negative when the rows run down.
    fn bmp(width: i32, height: i32) -> Vec<u8> {
        let mut bytes = b"BM".to_vec();
        bytes.extend([0; 12]);
        bytes.extend(40u32.to_le_bytes());
        bytes.extend(width.to_le_bytes());
        bytes.extend(height.to_le_bytes());
        bytes
    }

    // A one-page A4 PDF.
    fn pdf() -> Vec<u8> {
        let mut document = Document::with_version("1.5");
        let pages = document.new_object_id();
        let a4 = [0.0, 0.0, 595.0, 842.0].map(Object::Real).to_vec();
        let page = document
            .add_object(dictionary! { "Type" => "Page", "Parent" => pages, "MediaBox" => a4 });
        let tree = dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 };
        document.objects.insert(pages, Object::Dictionary(tree));
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        document.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn raster_images_report_their_pixel_size() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(dir.path(), "a.png", &png(1200, 700));
        assert_eq!(media_size(&file), size(1200.0, 700.0));
    }

    #[test]
    fn a_bmp_reports_its_size_whichever_way_its_rows_run() {
        let dir = tempfile::tempdir().unwrap();
        let up = write(dir.path(), "a.bmp", &bmp(20000, 10000));
        assert_eq!(media_size(&up), size(20000.0, 10000.0));
        let down = write(dir.path(), "b.bmp", &bmp(20000, -10000));
        assert_eq!(media_size(&down), size(20000.0, 10000.0));
    }

    #[test]
    fn a_bmp_with_the_old_short_header_reports_its_size() {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = b"BM".to_vec();
        bytes.extend([0; 12]);
        bytes.extend(12u32.to_le_bytes());
        bytes.extend(60000u16.to_le_bytes());
        bytes.extend(50000u16.to_le_bytes());
        let file = write(dir.path(), "a.bmp", &bytes);
        assert_eq!(media_size(&file), size(60000.0, 50000.0));
    }

    #[test]
    fn a_bmp_cut_short_or_with_no_width_has_no_size() {
        let dir = tempfile::tempdir().unwrap();
        let cut = write(dir.path(), "a.bmp", &bmp(200, 100)[..25]);
        assert_eq!(media_size(&cut), None);
        let empty = write(dir.path(), "b.bmp", &bmp(0, 100));
        assert_eq!(media_size(&empty), None);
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
    fn a_pdf_is_not_measured() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(dir.path(), "a.pdf", &pdf());
        assert_eq!(media_size(&file), None);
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
    fn other_or_unreadable_files_have_no_size() {
        let dir = tempfile::tempdir().unwrap();
        let text = write(dir.path(), "a.txt", b"hello");
        assert_eq!(media_size(&text), None);
        let broken = write(dir.path(), "b.pdf", b"%PDF-1.4\nnot really");
        assert_eq!(media_size(&broken), None);
        assert_eq!(media_size(&dir.path().join("missing.png")), None);
    }
}
