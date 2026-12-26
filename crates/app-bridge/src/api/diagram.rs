// Mermaid drawn without a browser (docs/agent/spike-8c-diagrams-math.md): merman lays it out
// with SVG text labels (never HTML), then usvg resolves its markers, CSS and fonts and turns
// the text into outlines, so flutter_svg draws plain shapes. Runs off the UI thread.

use std::sync::LazyLock;

use crate::api::app::BridgeError;

// Longer sources are refused rather than laid out, as note text is untrusted.
const MAX_SOURCE: usize = 64 * 1024;

// Largest SVG handed to flutter_svg; 500 commits take about 5 MB.
const MAX_SVG: usize = 8 * 1024 * 1024;

// The app's UI font, so labels look the same on every machine.
const INTER: &[u8] = include_bytes!("../../../../app/fonts/Inter-Regular.ttf");

static RENDERER: LazyLock<merman::Renderer> = LazyLock::new(merman::Renderer::fast);

// Mermaid asks for sans-serif last; every generic family is Inter.
static FONTS: LazyLock<usvg::FontdbResolver> = LazyLock::new(|| {
    usvg::FontdbResolver::new(|| {
        let mut fonts = usvg::fontdb::Database::new();
        fonts.load_font_data(INTER.to_vec());
        fonts.set_sans_serif_family("Inter");
        fonts.set_serif_family("Inter");
        fonts.set_monospace_family("Inter");
        fonts
    })
});

// The diagram in `source` as SVG with only paths, in the dark or the neutral theme (as the
// React app picks them); a parse error or an unknown diagram type comes back in words.
pub fn render_mermaid(source: String, dark: bool) -> Result<String, BridgeError> {
    if source.len() > MAX_SOURCE {
        return Err(diagram_error("This diagram is too long to draw."));
    }
    let svg = RENDERER
        .render_svg(&with_settings(&source, dark))
        .map_err(|error| diagram_error(&error.to_string()))?;
    let resolvers = usvg::Resolvers {
        font: &*FONTS,
        // Nothing outside the diagram is ever read: no files, no data URLs.
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let tree = usvg::Tree::from_str(svg.svg(), &usvg::Options::default(), &resolvers)
        .map_err(|error| diagram_error(&error.to_string()))?;
    let drawing = tree.to_string(&usvg::WriteOptions {
        preserve_text: false,
        ..usvg::WriteOptions::default()
    });
    if drawing.len() > MAX_SVG {
        return Err(diagram_error("This diagram is too large to draw."));
    }
    Ok(drawing)
}

fn diagram_error(words: &str) -> BridgeError {
    BridgeError {
        code: "DIAGRAM_INVALID".to_owned(),
        message: words.lines().next().unwrap_or(words).to_owned(),
    }
}

// The source with our settings first, after any front-matter (which must open it).
fn with_settings(source: &str, dark: bool) -> String {
    let theme = if dark { "dark" } else { "neutral" };
    let directive = format!(
        "%%{{init: {{\"theme\": \"{theme}\", \"htmlLabels\": false, \"securityLevel\": \"strict\"}}}}%%\n"
    );
    let split = source
        .strip_prefix("---\n")
        .and_then(|rest| rest.find("\n---\n"))
        .map_or(0, |end| end + "---\n".len() + "\n---\n".len());
    let (front, body) = source.split_at(split);
    format!("{front}{directive}{body}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flowchart_draws_as_paths_without_text_or_html() {
        let svg = render_mermaid("flowchart TD\nA[Start] --> B[Done]".to_owned(), false).unwrap();
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("<path"));
        assert!(!svg.contains("<text"));
        assert!(!svg.contains("foreignObject"));
    }

    #[test]
    fn the_dark_theme_draws_differently() {
        let source = "flowchart TD\nA --> B".to_owned();
        let light = render_mermaid(source.clone(), false).unwrap();
        let dark = render_mermaid(source, true).unwrap();
        assert_ne!(light, dark);
    }

    #[test]
    fn an_unknown_diagram_is_refused_in_words() {
        let error = render_mermaid("notadiagram\nA --> B".to_owned(), false)
            .err()
            .unwrap();
        assert_eq!(error.code, "DIAGRAM_INVALID");
        assert!(!error.message.is_empty());
    }

    #[test]
    fn a_drawing_too_large_to_show_is_refused_in_words() {
        let source = format!("gitGraph\n{}", "commit\n".repeat(1000));
        assert!(source.len() < MAX_SOURCE);
        let error = render_mermaid(source, false).err().unwrap();
        assert_eq!(error.code, "DIAGRAM_INVALID");
        assert_eq!(error.message, "This diagram is too large to draw.");
    }

    #[test]
    fn a_busy_diagram_still_draws() {
        let commits = format!("gitGraph\n{}", "commit\n".repeat(500));
        let steps: String = (0..200)
            .map(|step| format!("s{step} --> s{}\n", step + 1))
            .collect();
        for source in [commits, format!("flowchart TD\n{steps}")] {
            assert!(render_mermaid(source, false).is_ok());
        }
    }

    #[test]
    fn settings_go_after_front_matter() {
        let source = "---\ntitle: T\n---\nflowchart TD\nA-->B";
        let set = with_settings(source, false);
        assert!(set.starts_with("---\ntitle: T\n---\n%%{init:"));
        assert!(with_settings("pie\n", true).starts_with("%%{init: {\"theme\": \"dark\""));
    }
}
