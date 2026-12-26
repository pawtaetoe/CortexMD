// Files the editor puts in a page and shows from it: a pasted or dropped file stored as an
// attachment with its embed (docs/01 §3), the desktop clipboard's image, and a PDF's first
// page drawn by hayro for its preview. No WebView and no PDFium: everything here is Rust.

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use serde::Deserialize;
use tokio::sync::{Mutex, oneshot};
use tokio::time::timeout;

use crate::api::app::{BridgeError, CortexApp};
use crate::api::page::{PageDoc, page_doc};
use crate::core_calls::{NoteBody, invalid, on_runtime, typed};

// Largest PDF drawn, as the vault's own attachment limit (MAX_ATTACHMENT_BYTES).
const MAX_PDF_BYTES: u64 = 100 * 1024 * 1024;
// A preview's width in pixels is kept within these, its height to `MAX_SIDE`.
const MIN_WIDTH: u32 = 64;
const MAX_SIDE: u32 = 4096;
// Longest a preview draws before its card shows instead.
const DRAW_LIMIT: Duration = Duration::from_secs(10);
// Drawings left running past the limit before previews stop until a restart.
const MAX_ABANDONED: usize = 2;
// Given-up files remembered; finished ones are forgotten oldest first.
const MAX_REMEMBERED: usize = 32;
static PREVIEWS: Previews = Previews::new(DRAW_LIMIT);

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
// wide on white; refused for files over 100 MB, ones that aren't PDFs, empty ones, and ones
// that take too long to draw.
pub async fn pdf_first_page(file: String, width: u32) -> Result<PdfPage, BridgeError> {
    on_runtime(async move {
        let stamp = FileStamp::of(&file);
        PREVIEWS
            .draw(stamp, move || draw_first_page(&file, width))
            .await
    })
    .await
}

// A file as it was when asked for, so a changed one is tried again.
#[derive(PartialEq)]
struct FileStamp {
    path: String,
    size: u64,
    modified: Option<SystemTime>,
}

impl FileStamp {
    // A missing file gets an empty stamp; drawing it then fails.
    fn of(path: &str) -> Self {
        let metadata = std::fs::metadata(path).ok();
        Self {
            path: path.to_owned(),
            size: metadata.as_ref().map_or(0, std::fs::Metadata::len),
            modified: metadata.and_then(|metadata| metadata.modified().ok()),
        }
    }
}

// A drawing past the limit; its thread can't be stopped.
struct GivenUp {
    file: FileStamp,
    thread: JoinHandle<()>,
}

// Draws previews one at a time, each on a thread of its own, so a drawing that never ends
// holds up nothing else.
struct Previews {
    // Held while drawing; too many threads still running end previews.
    given_up: Mutex<Vec<GivenUp>>,
    limit: Duration,
}

impl Previews {
    const fn new(limit: Duration) -> Self {
        Self {
            given_up: Mutex::const_new(Vec::new()),
            limit,
        }
    }

    async fn draw<T: Send + 'static>(
        &self,
        file: FileStamp,
        drawing: impl FnOnce() -> Result<T, BridgeError> + Send + 'static,
    ) -> Result<T, BridgeError> {
        let too_long = || invalid("This PDF takes too long to preview. Open it to read it.");
        let mut given_up = self.given_up.lock().await;
        if given_up.iter().any(|given| given.file == file) {
            return Err(too_long());
        }
        let running = given_up.iter().filter(|given| !given.thread.is_finished());
        if running.count() >= MAX_ABANDONED {
            return Err(invalid(
                "PDF previews are off until CortexMD restarts. Open this one to read it.",
            ));
        }
        let (done, drawn) = oneshot::channel();
        let thread = std::thread::Builder::new()
            .name("cortex-preview".to_owned())
            .spawn(move || {
                // Nobody listens once given up on.
                let _ = done.send(drawing());
            })
            .map_err(BridgeError::internal)?;
        match timeout(self.limit, drawn).await {
            Ok(result) => result.map_err(BridgeError::internal)?,
            Err(_) => {
                given_up.push(GivenUp { file, thread });
                if given_up.len() > MAX_REMEMBERED
                    && let Some(oldest) =
                        given_up.iter().position(|given| given.thread.is_finished())
                {
                    given_up.remove(oldest);
                }
                Err(too_long())
            }
        }
    }
}

fn draw_first_page(file: &str, width: u32) -> Result<PdfPage, BridgeError> {
    let unreadable = || invalid("This PDF can’t be shown. Open it to read it.");
    let size = std::fs::metadata(file).map_err(|_| unreadable())?.len();
    if size > MAX_PDF_BYTES {
        return Err(invalid(
            "This PDF is too large to preview. Open it to read it.",
        ));
    }
    let data = std::fs::read(file).map_err(|_| unreadable())?;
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
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    use super::*;

    type Drawing = Box<dyn FnOnce() -> Result<u8, BridgeError> + Send>;

    fn drawn(previews: &Previews, file: &str, drawing: Drawing) -> Result<u8, BridgeError> {
        crate::runtime::runtime().block_on(previews.draw(FileStamp::of(file), drawing))
    }

    // A drawing that runs until its sender is dropped.
    fn stuck() -> (mpsc::Sender<()>, Drawing) {
        let (release, wait) = mpsc::channel::<()>();
        let drawing = move || {
            let _ = wait.recv();
            Ok(0)
        };
        (release, Box::new(drawing))
    }

    fn refusal(result: Result<u8, BridgeError>) -> String {
        result.expect_err("refused").message
    }

    // A one-page PDF, 200 by 100 points, with a black square at its lower left.
    fn square_pdf() -> Vec<u8> {
        let content = "0 0 0 rg 0 0 50 50 re f\n";
        pdf_of(&[
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R >>".to_owned(),
            format!(
                "<< /Length {} >>\nstream\n{content}endstream",
                content.len()
            ),
        ])
    }

    // A PDF of `objects`, the first its catalog.
    fn pdf_of(objects: &[String]) -> Vec<u8> {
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
        let page = first_page(file.to_string_lossy().into_owned()).expect("drawn");
        assert_eq!((page.width, page.height), (400, 200));
        // The square fills 100 by 100 pixels at the bottom left; the rest is white.
        assert_eq!(pixel(&page.png, 10, 190), [0, 0, 0, 255]);
        assert_eq!(pixel(&page.png, 300, 50), [255, 255, 255, 255]);
    }

    // One page drawing `depth` nested forms, each drawing the next ten times.
    fn nested_forms_pdf(depth: usize) -> Vec<u8> {
        let stream = |entries: &str, data: &str| {
            format!(
                "<< {entries} /Length {} >>\nstream\n{data}\nendstream",
                data.len()
            )
        };
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R \
             /Resources << /XObject << /F 5 0 R >> >> >>"
                .to_owned(),
            stream("", "/F Do"),
        ];
        let form = "/Type /XObject /Subtype /Form /BBox [0 0 200 100]";
        for _ in 1..depth {
            let next = objects.len() + 2;
            let resources = format!("{form} /Resources << /XObject << /F {next} 0 R >> >>");
            objects.push(stream(&resources, &"/F Do ".repeat(10)));
        }
        objects.push(stream(form, "0 0 5 5 re f"));
        pdf_of(&objects)
    }

    #[test]
    fn a_pdf_that_draws_forever_is_given_up_on() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let file = dir.path().join("forms.pdf");
        std::fs::write(&file, nested_forms_pdf(9)).expect("written");
        let file = file.to_string_lossy().into_owned();
        let (done, waiting) = std::sync::mpsc::channel();
        std::thread::spawn(move || done.send(first_page(file).is_ok()));
        let drawn = waiting.recv_timeout(std::time::Duration::from_secs(30));
        assert_eq!(drawn, Ok(false), "still drawing after 30 s");
    }

    #[test]
    fn a_file_that_is_not_a_pdf_is_refused_in_words() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let file = dir.path().join("note.pdf");
        std::fs::write(&file, b"not a pdf").expect("written");
        let refused = first_page(file.to_string_lossy().into_owned())
            .err()
            .expect("refused");
        assert_eq!(refused.code, "PATH_INVALID");
        assert!(refused.message.contains("can’t be shown"));
        let missing = first_page(dir.path().join("gone.pdf").to_string_lossy().into());
        assert!(missing.is_err());
    }

    fn first_page(file: String) -> Result<PdfPage, BridgeError> {
        crate::runtime::runtime().block_on(pdf_first_page(file, 400))
    }

    #[test]
    fn previews_stop_after_two_drawings_are_given_up_on() {
        let previews = Previews::new(Duration::from_millis(200));
        // Held until the test ends, so these drawings never finish.
        let (_first, first) = stuck();
        let (_second, second) = stuck();
        assert!(refusal(drawn(&previews, "a.pdf", first)).contains("too long"));
        let between = drawn(&previews, "b.pdf", Box::new(|| Ok(1)));
        assert_eq!(between.ok(), Some(1));
        assert!(refusal(drawn(&previews, "c.pdf", second)).contains("too long"));
        let after = drawn(&previews, "d.pdf", Box::new(|| Ok(2)));
        assert!(refusal(after).contains("until CortexMD restarts"));
    }

    #[test]
    fn one_slow_file_asked_for_twice_leaves_previews_on() {
        let previews = Previews::new(Duration::from_millis(200));
        let (_release, slow) = stuck();
        assert!(refusal(drawn(&previews, "slow.pdf", slow)).contains("too long"));
        let again = drawn(&previews, "slow.pdf", Box::new(|| panic!("drawn again")));
        assert!(refusal(again).contains("too long"));
        let other = drawn(&previews, "plain.pdf", Box::new(|| Ok(1)));
        assert_eq!(other.ok(), Some(1));
    }

    #[test]
    fn a_thread_that_finishes_no_longer_counts_as_stuck() {
        let previews = Previews::new(Duration::from_millis(200));
        let (release, first) = stuck();
        let (_second, second) = stuck();
        assert!(drawn(&previews, "a.pdf", first).is_err());
        assert!(drawn(&previews, "b.pdf", second).is_err());
        drop(release);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while drawn(&previews, "c.pdf", Box::new(|| Ok(1))).is_err() {
            assert!(std::time::Instant::now() < deadline, "previews stayed off");
            std::thread::sleep(Duration::from_millis(10));
        }
        // The file itself stays given up on.
        let slow = drawn(&previews, "a.pdf", Box::new(|| Ok(1)));
        assert!(refusal(slow).contains("too long"));
    }

    #[test]
    fn a_changed_file_is_drawn_again() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("a.pdf");
        std::fs::write(&path, b"slow").expect("written");
        let file = path.to_string_lossy().into_owned();
        let previews = Previews::new(Duration::from_millis(200));
        let (_release, slow) = stuck();
        assert!(drawn(&previews, &file, slow).is_err());
        std::fs::write(&path, b"rewritten").expect("written");
        assert_eq!(drawn(&previews, &file, Box::new(|| Ok(1))).ok(), Some(1));
    }

    #[test]
    fn previews_are_drawn_one_at_a_time() {
        static DRAWING: AtomicUsize = AtomicUsize::new(0);
        let previews = Previews::new(DRAW_LIMIT);
        let drawing = || {
            previews.draw(FileStamp::of("a.pdf"), || {
                let others = DRAWING.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(50));
                DRAWING.fetch_sub(1, Ordering::SeqCst);
                Ok(others)
            })
        };
        let (first, second) =
            crate::runtime::runtime().block_on(async { tokio::join!(drawing(), drawing()) });
        assert_eq!((first.ok(), second.ok()), (Some(0), Some(0)));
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
