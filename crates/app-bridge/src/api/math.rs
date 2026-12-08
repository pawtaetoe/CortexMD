// TeX laid out by RaTeX (docs/agent/spike-8c-diagrams-math.md): KaTeX-compatible layout,
// with every glyph turned into outlines from the KaTeX fonts compiled in, so Flutter only
// fills paths and needs no math fonts of its own. Laid out synchronously, as it takes well
// under a millisecond, so inline math is in place on the line's first frame.

use std::collections::HashMap;
use std::sync::LazyLock;

use ab_glyph::{Font, FontRef, OutlineCurve};
use flutter_rust_bridge::frb;
use ratex_font::FontId;
use ratex_layout::{LayoutOptions, layout, to_display_list, validate_layout};
use ratex_types::color::Color;
use ratex_types::display_item::{DisplayItem, DisplayList};
use ratex_types::math_style::MathStyle;
use ratex_types::path_command::PathCommand;

use crate::api::app::BridgeError;

// Longer TeX is refused rather than laid out, as note text is untrusted.
const MAX_TEX: usize = 8 * 1024;
// An unfilled path's stroke, in ems (RaTeX's SVG export uses 1.5 at 40 px).
const STROKE_EM: f32 = 0.0375;

// Path operations, each followed by its points in ems, y down from the formula's top.
pub const OP_MOVE: f32 = 0.0;
pub const OP_LINE: f32 = 1.0;
pub const OP_QUAD: f32 = 2.0;
pub const OP_CUBIC: f32 = 3.0;
pub const OP_CLOSE: f32 = 4.0;

// One shape to paint: filled, or stroked `STROKE_EM` wide; `color` as ARGB, None for the
// text's own colour.
pub struct MathPath {
    pub ops: Vec<f32>,
    pub fill: bool,
    pub color: Option<u32>,
}

// A formula in ems: `height` above the baseline, `depth` below it.
pub struct MathLayout {
    pub width: f64,
    pub height: f64,
    pub depth: f64,
    pub paths: Vec<MathPath>,
}

// `tex` laid out inline (`display` false) or as a block; a parse error comes back in words.
#[frb(sync)]
pub fn math_layout(tex: String, display: bool) -> Result<MathLayout, BridgeError> {
    if tex.len() > MAX_TEX {
        return Err(math_error("This formula is too long to show."));
    }
    let ast = ratex_parser::parser::parse(&tex).map_err(|error| math_error(&error.to_string()))?;
    let style = if display {
        MathStyle::Display
    } else {
        MathStyle::Text
    };
    let laid_out = layout(&ast, &LayoutOptions::default().with_style(style));
    validate_layout(&laid_out).map_err(|error| math_error(&error))?;
    Ok(paths_of(&to_display_list(&laid_out)))
}

fn math_error(words: &str) -> BridgeError {
    BridgeError {
        code: "MATH_INVALID".to_owned(),
        message: words.to_owned(),
    }
}

// The KaTeX fonts, parsed once.
static FONTS: LazyLock<HashMap<FontId, FontRef<'static>>> = LazyLock::new(|| {
    FONT_FILES
        .iter()
        .filter_map(|(id, file)| {
            let bytes = match ratex_katex_fonts::ttf_bytes(file)? {
                std::borrow::Cow::Borrowed(bytes) => bytes,
                std::borrow::Cow::Owned(_) => return None,
            };
            FontRef::try_from_slice(bytes).ok().map(|font| (*id, font))
        })
        .collect()
});

const FONT_FILES: &[(FontId, &str)] = &[
    (FontId::MainRegular, "KaTeX_Main-Regular.ttf"),
    (FontId::MainBold, "KaTeX_Main-Bold.ttf"),
    (FontId::MainItalic, "KaTeX_Main-Italic.ttf"),
    (FontId::MainBoldItalic, "KaTeX_Main-BoldItalic.ttf"),
    (FontId::MathItalic, "KaTeX_Math-Italic.ttf"),
    (FontId::MathBoldItalic, "KaTeX_Math-BoldItalic.ttf"),
    (FontId::AmsRegular, "KaTeX_AMS-Regular.ttf"),
    (FontId::CaligraphicRegular, "KaTeX_Caligraphic-Regular.ttf"),
    (FontId::FrakturRegular, "KaTeX_Fraktur-Regular.ttf"),
    (FontId::FrakturBold, "KaTeX_Fraktur-Bold.ttf"),
    (FontId::SansSerifRegular, "KaTeX_SansSerif-Regular.ttf"),
    (FontId::SansSerifBold, "KaTeX_SansSerif-Bold.ttf"),
    (FontId::SansSerifItalic, "KaTeX_SansSerif-Italic.ttf"),
    (FontId::ScriptRegular, "KaTeX_Script-Regular.ttf"),
    (FontId::TypewriterRegular, "KaTeX_Typewriter-Regular.ttf"),
    (FontId::Size1Regular, "KaTeX_Size1-Regular.ttf"),
    (FontId::Size2Regular, "KaTeX_Size2-Regular.ttf"),
    (FontId::Size3Regular, "KaTeX_Size3-Regular.ttf"),
    (FontId::Size4Regular, "KaTeX_Size4-Regular.ttf"),
];

// Black is what RaTeX gives text with no `\color`, so it paints in the text's colour.
fn color_of(color: &Color) -> Option<u32> {
    if *color == Color::BLACK {
        return None;
    }
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    Some(channel(color.a) << 24 | channel(color.r) << 16 | channel(color.g) << 8 | channel(color.b))
}

// The display list as paths; glyphs of one colour in a row share one path.
fn paths_of(list: &DisplayList) -> MathLayout {
    let mut paths: Vec<MathPath> = Vec::new();
    let mut glyphs: Option<MathPath> = None;
    for item in &list.items {
        if let DisplayItem::GlyphPath {
            x,
            y,
            scale,
            font,
            char_code,
            color,
        } = item
        {
            let color = color_of(color);
            if glyphs.as_ref().is_some_and(|run| run.color != color) {
                paths.extend(glyphs.take());
            }
            let run = glyphs.get_or_insert_with(|| MathPath {
                ops: Vec::new(),
                fill: true,
                color,
            });
            glyph_ops(
                &mut run.ops,
                *x as f32,
                *y as f32,
                *scale as f32,
                font,
                *char_code,
            );
            continue;
        }
        paths.extend(glyphs.take());
        match item {
            DisplayItem::Line {
                x,
                y,
                width,
                thickness,
                color,
                dashed,
            } => {
                let (x, y, width, thickness) =
                    (*x as f32, *y as f32, *width as f32, *thickness as f32);
                let mut ops = Vec::new();
                if *dashed {
                    let dash = thickness * 3.0;
                    let mut at = x;
                    while at < x + width {
                        rect_ops(
                            &mut ops,
                            at,
                            y - thickness / 2.0,
                            dash.min(x + width - at),
                            thickness,
                        );
                        at += dash * 2.0;
                    }
                } else {
                    rect_ops(&mut ops, x, y - thickness / 2.0, width, thickness);
                }
                paths.push(MathPath {
                    ops,
                    fill: true,
                    color: color_of(color),
                });
            }
            DisplayItem::Rect {
                x,
                y,
                width,
                height,
                color,
            } => {
                let mut ops = Vec::new();
                rect_ops(
                    &mut ops,
                    *x as f32,
                    *y as f32,
                    *width as f32,
                    *height as f32,
                );
                paths.push(MathPath {
                    ops,
                    fill: true,
                    color: color_of(color),
                });
            }
            DisplayItem::Path {
                x,
                y,
                commands,
                fill,
                color,
            } => {
                let color = color_of(color);
                // Filled, each subpath fills on its own, as RaTeX's SVG export draws them.
                let parts: Vec<&[PathCommand]> = if *fill {
                    commands
                        .split_inclusive(|command| matches!(command, PathCommand::Close))
                        .collect()
                } else {
                    vec![commands.as_slice()]
                };
                for part in parts {
                    paths.push(MathPath {
                        ops: command_ops(*x as f32, *y as f32, part),
                        fill: *fill,
                        color,
                    });
                }
            }
            DisplayItem::GlyphPath { .. } => {}
        }
    }
    paths.extend(glyphs);
    MathLayout {
        width: list.width,
        height: list.height,
        depth: list.depth,
        paths,
    }
}

fn rect_ops(ops: &mut Vec<f32>, x: f32, y: f32, width: f32, height: f32) {
    ops.extend([
        OP_MOVE,
        x,
        y,
        OP_LINE,
        x + width,
        y,
        OP_LINE,
        x + width,
        y + height,
        OP_LINE,
        x,
        y + height,
        OP_CLOSE,
    ]);
}

fn command_ops(x: f32, y: f32, commands: &[PathCommand]) -> Vec<f32> {
    let mut ops = Vec::with_capacity(commands.len() * 4);
    let at = |px: f64, py: f64| [x + px as f32, y + py as f32];
    for command in commands {
        match *command {
            PathCommand::MoveTo { x: px, y: py } => {
                ops.push(OP_MOVE);
                ops.extend(at(px, py));
            }
            PathCommand::LineTo { x: px, y: py } => {
                ops.push(OP_LINE);
                ops.extend(at(px, py));
            }
            PathCommand::QuadTo {
                x1,
                y1,
                x: px,
                y: py,
            } => {
                ops.push(OP_QUAD);
                ops.extend(at(x1, y1));
                ops.extend(at(px, py));
            }
            PathCommand::CubicTo {
                x1,
                y1,
                x2,
                y2,
                x: px,
                y: py,
            } => {
                ops.push(OP_CUBIC);
                ops.extend(at(x1, y1));
                ops.extend(at(x2, y2));
                ops.extend(at(px, py));
            }
            PathCommand::Close => ops.push(OP_CLOSE),
        }
    }
    ops
}

// One glyph's outline at (`x`, `y`) on its baseline, `em` ems tall; a character no KaTeX
// font has draws nothing.
fn glyph_ops(ops: &mut Vec<f32>, x: f32, y: f32, em: f32, font: &str, char_code: u32) {
    let id = FontId::parse(font).unwrap_or(FontId::MainRegular);
    let Some(face) = FONTS.get(&id).or_else(|| FONTS.get(&FontId::MainRegular)) else {
        return;
    };
    let glyph = face.glyph_id(ratex_font::katex_ttf_glyph_char(id, char_code));
    if glyph.0 == 0 {
        return;
    }
    let Some(outline) = face.outline(glyph) else {
        return;
    };
    let scale = em / face.units_per_em().unwrap_or(1000.0);
    let point = |p: ab_glyph::Point| [x + p.x * scale, y - p.y * scale];
    let mut last: Option<[f32; 2]> = None;
    for curve in &outline.curves {
        let (start, end) = match curve {
            OutlineCurve::Line(a, b) => (*a, *b),
            OutlineCurve::Quad(a, _, b) => (*a, *b),
            OutlineCurve::Cubic(a, _, _, b) => (*a, *b),
        };
        let from = point(start);
        let moved =
            last.is_none_or(|[lx, ly]| (lx - from[0]).abs() > 1e-4 || (ly - from[1]).abs() > 1e-4);
        if moved {
            if last.is_some() {
                ops.push(OP_CLOSE);
            }
            ops.push(OP_MOVE);
            ops.extend(from);
        }
        match curve {
            OutlineCurve::Line(_, b) => {
                ops.push(OP_LINE);
                ops.extend(point(*b));
            }
            OutlineCurve::Quad(_, c, b) => {
                ops.push(OP_QUAD);
                ops.extend(point(*c));
                ops.extend(point(*b));
            }
            OutlineCurve::Cubic(_, c1, c2, b) => {
                ops.push(OP_CUBIC);
                ops.extend(point(*c1));
                ops.extend(point(*c2));
                ops.extend(point(*b));
            }
        }
        last = Some(point(end));
    }
    if last.is_some() {
        ops.push(OP_CLOSE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fraction_lays_out_as_its_glyphs_and_a_bar() {
        let layout = math_layout(r"\frac{a}{b}".to_owned(), true).unwrap();
        assert!(layout.width > 0.0 && layout.height > 0.0 && layout.depth > 0.0);
        assert_eq!(layout.paths.len(), 2);
        assert!(
            layout
                .paths
                .iter()
                .all(|path| path.fill && path.color.is_none())
        );
        // The bar is one rectangle: move, three lines, close.
        assert!(layout.paths.iter().any(|path| path.ops.len() == 13));
        assert!(layout.paths.iter().all(|path| path.ops[0] == OP_MOVE));
    }

    #[test]
    fn chemistry_and_units_lay_out() {
        assert!(math_layout(r"\ce{H2O}".to_owned(), false).is_ok());
        assert!(math_layout(r"\pu{123 kJ/mol}".to_owned(), false).is_ok());
    }

    #[test]
    fn a_colour_paints_in_that_colour() {
        let layout = math_layout(r"\color{red}{x}".to_owned(), false).unwrap();
        assert_eq!(layout.paths[0].color, Some(0xFFFF0000));
    }

    #[test]
    fn an_unknown_command_or_too_long_tex_is_refused_in_words() {
        let error = math_layout(r"\notacommand{x}".to_owned(), false)
            .err()
            .unwrap();
        assert_eq!(error.code, "MATH_INVALID");
        assert!(!error.message.is_empty());
        let long = "x".repeat(MAX_TEX + 1);
        assert_eq!(math_layout(long, false).err().unwrap().code, "MATH_INVALID");
    }
}
