use std::cell::Cell;

use serde::de::{DeserializeOwned, DeserializeSeed, EnumAccess, IgnoredAny};
use serde::de::{Deserializer, MapAccess, SeqAccess, VariantAccess, Visitor};

// YAML a person could write stays far below each limit; a note over one reads as if it wasn't
// YAML. Without them a small note can keep the parser busy for minutes.
pub(crate) const MAX_BYTES: usize = 256 * 1024;
// The parser looks at every open bracket for each token it reads, and gives up on values
// nested over 128 deep only at the end.
const MAX_OPEN_BRACKETS: usize = 256;
// Bytes times open brackets, so the largest texts may nest less than small ones.
const MAX_LOOKS: usize = 32 * MAX_BYTES;
// Work left once parsed, in bytes: many times what `MAX_BYTES` without aliases comes to.
const MAX_WORK: usize = 16 * MAX_BYTES;
const NODE_WORK: usize = 8;
// No text this short holds enough clashing keys to matter.
const SHORT_BYTES: usize = 4 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum YamlError {
    #[error("is too large or too deeply nested to read")]
    TooMuch,
    #[error(transparent)]
    Invalid(#[from] serde_norway::Error),
}

// Reads YAML from a note or another file people write. The only way in: `serde_norway` alone
// has no limit on the time and memory some small texts take.
pub fn read_yaml<T: DeserializeOwned>(text: &str) -> Result<T, YamlError> {
    if text.len() > MAX_BYTES {
        return Err(YamlError::TooMuch);
    }
    let open = most_open_brackets(text);
    if open > MAX_OPEN_BRACKETS || open * text.len() > MAX_LOOKS {
        return Err(YamlError::TooMuch);
    }
    let aliases = text.contains('&') && text.contains('*');
    if (aliases || text.len() > SHORT_BYTES) && !fits_work(text, aliases) {
        return Err(YamlError::TooMuch);
    }
    Ok(serde_norway::from_str(text)?)
}

// At least as many flow brackets as the parser ever has open at once in `text`, without
// telling quotes, comments and text apart:
// - A bracket closed again is let go only where both must count or neither does, so nothing
//   that could start a quote, comment or tag may stand between them.
// - After an open bracket a quote surely starts text, which is passed over as a whole, and one
//   inside a word surely doesn't.
fn most_open_brackets(text: &str) -> usize {
    let bytes = text.as_bytes();
    let (mut settled, mut pending, mut most) = (0, 0_usize, 0);
    let mut at = 0;
    // The last byte that isn't blank, and whether blanks followed it.
    let (mut last, mut spaced) = (b' ', false);
    while let Some(&byte) = bytes.get(at) {
        at += 1;
        match byte {
            b'[' | b'{' => {
                pending += 1;
                most = most.max(settled + pending);
            }
            b']' | b'}' => pending = pending.saturating_sub(1),
            b'"' | b'\'' => {
                let starts = matches!(last, b'[' | b'{' | b',') || (last == b':' && spaced);
                let quoted = (pending > 0 && starts)
                    .then(|| quoted_len(&bytes[at..], byte))
                    .flatten();
                if let Some((len, inside)) = quoted {
                    most = most.max(settled + pending + inside);
                    at += len;
                } else if spaced || !last.is_ascii_alphanumeric() {
                    settled += pending;
                    pending = 0;
                }
            }
            b'#' | b'!' => {
                settled += pending;
                pending = 0;
            }
            _ => {}
        }
        match byte {
            b' ' | b'\t' | b'\r' | b'\n' => spaced = true,
            _ => (last, spaced) = (byte, false),
        }
    }
    most
}

// The length of the quoted text `rest` starts with, closing `quote` included, and the most
// brackets open in it. None when it never closes, or leaves a bracket open.
fn quoted_len(rest: &[u8], quote: u8) -> Option<(usize, usize)> {
    let (mut open, mut most, mut unsure) = (0_usize, 0, false);
    let mut at = 0;
    loop {
        let byte = *rest.get(at)?;
        at += 1;
        match byte {
            b'\\' if quote == b'"' => {
                unsure = true;
                at += 1;
            }
            // Doubled, a single quote stands for itself.
            _ if byte == quote && (quote == b'"' || rest.get(at) != Some(&quote)) => break,
            _ if byte == quote => {
                unsure = true;
                at += 1;
            }
            b'[' | b'{' => open += 1,
            b']' | b'}' => open = open.saturating_sub(1),
            b'"' | b'\'' | b'#' | b'!' => unsure = true,
            _ => {}
        }
        most = most.max(open);
    }
    (open == 0 && (most == 0 || !unsure)).then_some((at, most))
}

// Whether making values of `text` stays within `MAX_WORK`, each alias counted as all it stands
// for. Text that doesn't parse stops as early here as it does for the caller.
fn fits_work(text: &str, aliases: bool) -> bool {
    let left = Cell::new(Some(MAX_WORK));
    let walk = Walk {
        left: &left,
        // An alias reads its number anew each time, and a number doesn't say how long it was.
        number_work: if aliases { longest_number(text) } else { 0 },
    };
    let _ = walk.deserialize(serde_norway::Deserializer::from_str(text));
    left.get().is_some()
}

fn longest_number(text: &str) -> usize {
    text.split(|c: char| !(c.is_ascii_hexdigit() || "+-._xo".contains(c)))
        .map(str::len)
        .max()
        .unwrap_or_default()
}

// Goes over a value without keeping it, taking its work off `left`, which is None once used up.
#[derive(Clone, Copy)]
struct Walk<'a> {
    left: &'a Cell<Option<usize>>,
    number_work: usize,
}

// What a value comes to as a mapping's key.
struct Walked {
    work: usize,
    // Whether other such values can share its hash: any decimal, or a mapping.
    clashes: bool,
}

impl Walk<'_> {
    fn spend<E: serde::de::Error>(self, work: usize) -> Result<(), E> {
        self.left
            .set(self.left.get().and_then(|left| left.checked_sub(work)));
        match self.left.get() {
            Some(_) => Ok(()),
            None => Err(E::custom("too much work")),
        }
    }

    fn scalar<E: serde::de::Error>(self, len: usize, clashes: bool) -> Result<Walked, E> {
        let work = NODE_WORK + len;
        self.spend(work)?;
        Ok(Walked { work, clashes })
    }
}

impl<'de> DeserializeSeed<'de> for Walk<'_> {
    type Value = Walked;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Walked, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Walk<'_> {
    type Value = Walked;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("any YAML value")
    }

    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Walked, E> {
        self.scalar(0, false)
    }

    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Walked, E> {
        self.scalar(self.number_work, false)
    }

    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Walked, E> {
        self.scalar(self.number_work, false)
    }

    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Walked, E> {
        self.scalar(self.number_work, true)
    }

    fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Walked, E> {
        self.scalar(text.len(), false)
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Walked, E> {
        self.scalar(0, false)
    }

    fn visit_none<E: serde::de::Error>(self) -> Result<Walked, E> {
        self.scalar(0, false)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Walked, A::Error> {
        let mut all = self.scalar(0, false)?;
        while let Some(item) = items.next_element_seed(self)? {
            all.work += item.work;
            all.clashes |= item.clashes;
        }
        Ok(all)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Walked, A::Error> {
        let mut all = self.scalar(0, true)?;
        let mut clashing = 0;
        while let Some(key) = entries.next_key_seed(self)? {
            if key.clashes {
                // Compared with each clashing key before it.
                self.spend(clashing)?;
                clashing += key.work / NODE_WORK;
            }
            all.work += key.work + entries.next_value_seed(self)?.work;
        }
        Ok(all)
    }

    fn visit_enum<A: EnumAccess<'de>>(self, tagged: A) -> Result<Walked, A::Error> {
        let (IgnoredAny, value) = tagged.variant()?;
        value.newtype_variant_seed(self)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use serde_norway::Value;

    use super::*;

    fn too_much(text: &str) -> bool {
        matches!(read_yaml::<Value>(text), Err(YamlError::TooMuch))
    }

    // `unit` over and over, `len` bytes at most.
    fn filled(unit: &str, len: usize) -> String {
        unit.repeat(len / unit.len())
    }

    #[test]
    fn large_everyday_yaml_reads_as_without_limits() {
        let rows = |row: fn(usize) -> String, count| -> String { (0..count).map(row).collect() };
        for text in [
            String::new(),
            "title: Plan\ntags: [a, b]\ndue: 2026-01-02\n".to_owned(),
            // Property names, numbers among them.
            rows(|n| format!("key {n}: value {n}\n"), 5_000),
            rows(|n| format!("{n}: value\n"), 5_000),
            rows(|n| format!("{n}.5: value\n"), 300),
            // Relations and rows, over lines and on one.
            format!(
                "links:\n{}",
                rows(|n| format!("  - \"[[work/{n}|It's {n}]]\"\n"), 5_000)
            ),
            format!(
                "links: [{}]",
                rows(|n| format!("\"[[work/{n}]]\", "), 5_000)
            ),
            format!(
                "rows: [{}]",
                rows(
                    |n| format!("{{name: it's {n}, say: \"\\\"hi\\\"\", at: ['it''s', 2]}}, "),
                    5_000
                )
            ),
            format!(
                "base: &b [1, 2]\n{}",
                rows(|n| format!("k{n}: *b\n"), 5_000)
            ),
            format!(
                "about: |\n{}",
                filled("  Some [text] with 'quotes'.\n", 200_000)
            ),
            format!("about: \"{}\"", filled("some [text]\\n", 200_000)),
            format!("{}1{}", "[".repeat(100), "]".repeat(100)),
        ] {
            let value = read_yaml::<Value>(&text).unwrap();
            assert_eq!(value, serde_norway::from_str::<Value>(&text).unwrap());
        }
    }

    #[test]
    fn yaml_up_to_each_limit_is_not_too_much() {
        assert!(!too_much(&"a".repeat(MAX_BYTES)));
        assert!(too_much(&"a".repeat(MAX_BYTES + 1)));
        assert!(!too_much(&"[".repeat(MAX_OPEN_BRACKETS)));
        assert!(too_much(&"[".repeat(MAX_OPEN_BRACKETS + 1)));
        let nested = |deep: usize, len: usize| {
            let open = "[".repeat(deep);
            format!("{open}{}", "a".repeat(len - deep))
        };
        let len = MAX_LOOKS / 64;
        assert!(!too_much(&nested(64, len)));
        assert!(too_much(&nested(65, len)));
    }

    // Each takes seconds to minutes without limits.
    #[test]
    fn small_yaml_that_takes_long_is_too_much() {
        let floats: String = (0..20_000).map(|n| format!("{n}.5: \n")).collect();
        let maps: String = (0..10_000).map(|n| format!("? {{a: {n}}}\n")).collect();
        let started = Instant::now();
        for text in [
            filled("x: [[[\n", 100_000),
            filled("- {a: [\n", 100_000),
            filled("['\", ", 100_000),
            format!("{}{}", "[".repeat(300), filled("a, ", 100_000)),
            format!(
                "a: &a {}\nb: [{}]",
                "x".repeat(50_000),
                filled("*a, ", 50_000)
            ),
            format!(
                "a: &a [{}]\nb: [{}]",
                filled("1, ", 50_000),
                filled("*a, ", 50_000)
            ),
            format!(
                "a: &a 0x{}1\nb: [{}]",
                "0".repeat(50_000),
                filled("*a, ", 50_000)
            ),
            floats,
            maps,
        ] {
            assert!(too_much(&text), "{}", &text[..40]);
        }
        let took = started.elapsed();
        assert!(took < Duration::from_secs(30), "took {took:?}");
    }

    // Pieces of every kind of YAML put together at random and repeated.
    #[test]
    fn random_yaml_never_takes_long() {
        let pieces = [
            "[", "]", "{", "}", "[[[", "\"", "'", "\\", ", ", ": ", "? ", "- ", "\n", "\n  ", " #",
            "a", "x: ", "1.5", "0x1", "&a ", "*a", "*a, ", "!t ", "|\n", ">\n", "<<: ", "---\n",
            "é", "\t", "\u{2028}",
        ];
        let mut seed = 7_u64;
        let mut below = |limit: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % limit as u64) as usize
        };
        for _ in 0..150 {
            let mut text = String::new();
            for _ in 0..=below(3) {
                let unit: String = (0..=below(6))
                    .map(|_| pieces[below(pieces.len())])
                    .collect();
                text += &filled(&unit, 40_000);
            }
            let started = Instant::now();
            let _ = read_yaml::<Value>(&text);
            let took = started.elapsed();
            let start: String = text.chars().take(60).collect();
            assert!(took < Duration::from_secs(10), "took {took:?}: {start:?}");
        }
    }
}
