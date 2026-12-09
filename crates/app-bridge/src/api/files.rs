// Files the editor puts in a page and shows from it: a pasted or dropped file stored as an
// attachment with its embed (docs/01 §3), the desktop clipboard's image, and a PDF's first
// page drawn by hayro for its preview. No WebView and no PDFium: everything here is Rust.

use std::sync::Arc;

use serde::Deserialize;

use crate::api::app::{BridgeError, CortexApp};
use crate::api::page::{PageDoc, page_doc};
use crate::core_calls::{NoteBody, invalid, on_runtime, typed};

// Largest PDF drawn, as the vault's own attachment limit (MAX_ATTACHMENT_BYTES).
const MAX_PDF_BYTES: u64 = 100 * 1024 * 1024;
// A preview's width in pixels is kept within these, its height to `MAX_SIDE`.
const MIN_WIDTH: u32 = 64;
const MAX_SIDE: u32 = 4096;

// A stored file as its embed names it (`src`), and the page now holding the embed.
pub struct ImportedEmbed {
    pub src: String,
    pub name: Option<String>,
    pub page: PageDoc,
}

// A PDF page drawn as a PNG of `width` by `height` pixels.
pub struct PdfPage {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[derive(Deserialize)]
struct Imported {
    src: String,
    name: Option<String>,
    note: NoteBody,
}

impl CortexApp {
    // Stores `bytes` for the page at `path` still at `rev` and puts its embed before body
    // line `at` (None: at the end), in one commit; `name` is the file's own name, None for a
    // pasted image. STALE_REV if the page changed since `rev`.
    pub async fn import_file(
        &self,
        path: String,
        rev: String,
        at: Option<u32>,
        name: Option<String>,
        bytes: Vec<u8>,
    ) -> Result<ImportedEmbed, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            let at = at.map(|line| line as usize);
            let imported: Imported =
                typed(app.import_file(path.clone(), rev, at, name, bytes).await?)?;
            Ok(ImportedEmbed {
                src: imported.src,
                name: imported.name,
                page: page_doc(path, imported.note),
            })
        })
        .await
    }

    // Stores `bytes` as an image and makes it the cover of the page at `path` still at `rev`,
    // in one commit: its frontmatter's `cover` becomes `<id>.<ext>` (docs/01 §2). `name` is
    // the file's own name. Returns the page as it now is.
    pub async fn set_cover(
        &self,
        path: String,
        rev: String,
        name: Option<String>,
        bytes: Vec<u8>,
    ) -> Result<PageDoc, BridgeError> {
        let app = Arc::clone(&self.app);
        on_runtime(async move {
            // app-core reads its target percent-encoded; only `%` needs escaping in JSON.
            let target = serde_json::json!({ "path": path, "rev": rev, "name": name })
                .to_string()
                .replace('%', "%25");
            let set: Imported = typed(app.set_cover(Some(&bytes), Some(&target)).await?)?;
            Ok(page_doc(path, set.note))
        })
        .await
    }
}

// The image on the desktop clipboard as a PNG, None when it holds none (or on a phone, whose
// clipboard images arrive through the keyboard instead). Runs on a bridge worker.
pub fn clipboard_image() -> Option<Vec<u8>> {
    clipboard_rgba().and_then(|(rgba, width, height)| png_of(&rgba, width, height).ok())
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn clipboard_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let image = arboard::Clipboard::new().ok()?.get_image().ok()?;
    let (width, height) = (
        u32::try_from(image.width).ok()?,
        u32::try_from(image.height).ok()?,
    );
    Some((image.bytes.into_owned(), width, height))
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn clipboard_rgba() -> Option<(Vec<u8>, u32, u32)> {
    None
}

fn png_of(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, png::EncodingError> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    writer.finish()?;
    Ok(out)
}

// The first page of the PDF at `file` (an attachment's path on disk) drawn `width` pixels
// wide on white; refused for files over 100 MB, ones that aren't PDFs, and empty ones.
pub fn pdf_first_page(file: String, width: u32) -> Result<PdfPage, BridgeError> {
    let unreadable = || invalid("This PDF can’t be shown. Open it to read it.");
    let size = std::fs::metadata(&file).map_err(|_| unreadable())?.len();
    if size > MAX_PDF_BYTES {
        return Err(invalid(
            "This PDF is too large to preview. Open it to read it.",
        ));
    }
    let data = std::fs::read(&file).map_err(|_| unreadable())?;
    let pdf = hayro::hayro_syntax::Pdf::new(data).map_err(|_| unreadable())?;
    let pages = pdf.pages();
    let page = pages.first().ok_or_else(unreadable)?;
    let (page_width, page_height) = page.render_dimensions();
    if page_width <= 0.0 || page_height <= 0.0 {
        return Err(unreadable());
    }
    let wide = width.clamp(MIN_WIDTH, MAX_SIDE) as f32;
    let scale = (wide / page_width).min(MAX_SIDE as f32 / page_height);
    let pixmap = hayro::render(
        page,
        &hayro::RenderCache::new(),
        &Default::default(),
        &hayro::RenderSettings::default(),
        &hayro::PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        },
    );
    let (width, height) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
    // On white every pixel is opaque, so premultiplied RGBA is plain RGBA.
    let png = png_of(pixmap.data_as_u8_slice(), width, height).map_err(BridgeError::internal)?;
    Ok(PdfPage { png, width, height })
}

#[cfg(test)]
mod tests {
    use super::*;

    // A one-page PDF, 200 by 100 points, with a black square at its lower left.
    fn square_pdf() -> Vec<u8> {
        let content = "0 0 0 rg 0 0 50 50 re f\n";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R >>".to_owned(),
            format!(
                "<< /Length {} >>\nstream\n{content}endstream",
                content.len()
            ),
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend(format!("{} 0 obj\n{object}\nendobj\n", index + 1).bytes());
        }
        let xref = pdf.len();
        pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
        for offset in offsets {
            pdf.extend(format!("{offset:010} 00000 n \n").bytes());
        }
        pdf.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .bytes(),
        );
        pdf
    }

    fn pixel(png: &[u8], x: u32, y: u32) -> [u8; 4] {
        let decoder = png::Decoder::new(std::io::Cursor::new(png));
        let mut reader = decoder.read_info().expect("a PNG");
        let mut buffer = vec![0; reader.output_buffer_size().expect("a size")];
        let info = reader.next_frame(&mut buffer).expect("a frame");
        let at = ((y * info.width + x) * 4) as usize;
        [buffer[at], buffer[at + 1], buffer[at + 2], buffer[at + 3]]
    }

    #[test]
    fn the_first_page_is_drawn_at_the_width_asked_keeping_its_shape() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let file = dir.path().join("square.pdf");
        std::fs::write(&file, square_pdf()).expect("written");
        let page = pdf_first_page(file.to_string_lossy().into_owned(), 400).expect("drawn");
        assert_eq!((page.width, page.height), (400, 200));
        // The square fills 100 by 100 pixels at the bottom left; the rest is white.
        assert_eq!(pixel(&page.png, 10, 190), [0, 0, 0, 255]);
        assert_eq!(pixel(&page.png, 300, 50), [255, 255, 255, 255]);
    }

    #[test]
    fn a_file_that_is_not_a_pdf_is_refused_in_words() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let file = dir.path().join("note.pdf");
        std::fs::write(&file, b"not a pdf").expect("written");
        let refused = pdf_first_page(file.to_string_lossy().into_owned(), 400)
            .err()
            .expect("refused");
        assert_eq!(refused.code, "PATH_INVALID");
        assert!(refused.message.contains("can’t be shown"));
        let missing = pdf_first_page(dir.path().join("gone.pdf").to_string_lossy().into(), 400);
        assert!(missing.is_err());
    }

    #[test]
    fn a_cover_is_stored_and_named_in_the_frontmatter() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let page = dir.path().join("CortexMD/a 100%.md");
        std::fs::create_dir_all(page.parent().unwrap()).unwrap();
        std::fs::write(&page, "---\ntitle: A\n---\nText.\n").unwrap();
        let app = crate::api::app::tests::started(dir.path());
        let png = png_of(&[1, 2, 3, 255], 1, 1).expect("encoded");
        let doc = crate::runtime::runtime().block_on(async {
            let read = app.read_page("a 100%.md".to_owned()).await.unwrap();
            app.set_cover(
                "a 100%.md".to_owned(),
                read.note.rev,
                Some("sky.png".to_owned()),
                png,
            )
            .await
            .unwrap()
        });
        let text = std::fs::read_to_string(&page).unwrap();
        let cover = text
            .lines()
            .find_map(|line| line.strip_prefix("cover: "))
            .expect("a cover line");
        assert!(cover.ends_with(".png"), "{text}");
        assert!(doc.note.properties.unwrap().contains(cover));
    }

    #[test]
    fn rgba_round_trips_through_the_png() {
        let png = png_of(&[1, 2, 3, 255, 4, 5, 6, 255], 2, 1).expect("encoded");
        assert_eq!(pixel(&png, 1, 0), [4, 5, 6, 255]);
    }
}
