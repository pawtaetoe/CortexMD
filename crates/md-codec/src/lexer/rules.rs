// marked v17's GFM rules (lib/rules.ts), written out with JS class semantics.
// - `\s` is the ECMAScript whitespace set and `.` stops at line terminators.
// - `\d` and `\w` stay ASCII, as in JS.
// - Atomic `(?>...)` wraps line runs that never need backtracking.
//   fancy_regex stacks one entry per character otherwise, and gives up past 1M.

use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::js::{DOT, WS, re, re_unlimited};

const TAG: &str = "address|article|aside|base|basefont|blockquote|body|caption|center|col|colgroup|dd|details|dialog|dir|div|dl|dt|fieldset|figcaption|figure|footer|form|frame|frameset|h[1-6]|head|header|hr|html|iframe|legend|li|link|main|menu|menuitem|meta|nav|noframes|ol|optgroup|option|p|param|search|section|summary|table|tbody|td|tfoot|th|thead|title|tr|track|ul";

fn hr_body() -> String {
    r" {0,3}((?:-[\t ]*){3,}|(?:_[ \t]*){3,}|(?:\*[ \t]*){3,})(?:\n+|$)".to_string()
}

fn heading_interrupt() -> String {
    format!(r" {{0,3}}#{{1,6}}(?:[{WS}]|$)")
}

const BLOCKQUOTE_INTERRUPT: &str = r" {0,3}>";
const FENCES_INTERRUPT: &str = r" {0,3}(?:`{3,}+(?=[^`\n]*\n)|~{3,}+)(?>[^\n]*)\n";
const LIST_INTERRUPT: &str = r" {0,3}(?:[*+-]|1[.)])[ \t]";

fn html_interrupt() -> String {
    format!(r"</?(?:{TAG})(?: +|\n|/?>)|<(?:script|pre|style|textarea|!--)")
}

// GFM table, without its leading caret.
// A table's header over its delimiter row.
fn gfm_table_head() -> String {
    format!(r" *([^\n ](?>{DOT}*))\n {{0,3}}((?:\| *)?:?-+:? *(?:\| *:?-+:? *)*(?:\| *)?)",)
}

fn gfm_table_body() -> String {
    format!(
        r"{head}(?:\n((?:(?! *\n|{hr}|{heading}|{bq}|{code}|{fences}|{list}|{html})(?>{DOT}*)(?:\n|$))*)\n*|$)",
        head = gfm_table_head(),
        hr = hr_body(),
        heading = heading_interrupt(),
        bq = BLOCKQUOTE_INTERRUPT,
        code = r"(?: {4}| {0,3}\t)[^\n]",
        fences = FENCES_INTERRUPT,
        list = LIST_INTERRUPT,
        html = html_interrupt(),
    )
}

fn paragraph_body(with_table: bool) -> String {
    let table = if with_table {
        // Without the rows, which can be long and change nothing here.
        format!(r"|{}(?:\n|$)", gfm_table_head())
    } else {
        String::new()
    };
    format!(
        r"((?>[^\n]+)(?:\n(?!{hr}|{heading}|{bq}|{fences}|{list}|{html}{table}| +\n)(?>[^\n]+))*)",
        hr = hr_body(),
        heading = heading_interrupt(),
        bq = BLOCKQUOTE_INTERRUPT,
        fences = FENCES_INTERRUPT,
        list = LIST_INTERRUPT,
        html = html_interrupt(),
    )
}

fn lheading_interrupts() -> &'static str {
    r" {0,3}(?:[*+-]|[0-9]{1,9}[.)]) |(?: {4}| {0,3}\t)| {0,3}(?:`{3,}|~{3,})| {0,3}>| {0,3}#{1,6}| {0,3}<[^\n>]+>\n| {0,3}\|?(?:[:\- ]*\|)+[:\- ]*\n"
}

pub(crate) static NEWLINE: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:[ \t]*(?:\n|$))+"));
pub(crate) static BLOCK_CODE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^((?: {4}| {0,3}\t)[^\n]+(?:\n(?:[ \t]*(?:\n|$))*)?)+"));
// Unlimited, as is each pattern of a block of many lines: every line counts as backtracks.
// The default limit gave up near 70,000 lines, splitting the block slowly.
pub(crate) static FENCES: LazyLock<Regex> = LazyLock::new(|| {
    re_unlimited(
        r"^ {0,3}(`{3,}(?=[^`\n]*(?:\n|$))|~{3,})([^\n]*)(?:\n|$)(?:|([\s\S]*?)(?:\n|$))(?: {0,3}\1[~`]* *(?=\n|$)|$)",
    )
});
pub(crate) static HR: LazyLock<Regex> = LazyLock::new(|| re(&format!("^{}", hr_body())));
pub(crate) static HEADING: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^ {{0,3}}(#{{1,6}})(?=[{WS}]|$)({DOT}*)(?:\n+|$)"
    ))
});
pub(crate) static LHEADING: LazyLock<Regex> = LazyLock::new(|| {
    let interrupts = lheading_interrupts();
    re_unlimited(&format!(
        r"^(?!{interrupts})((?:(?>{DOT}+)|\n(?![{WS}]*?\n|{interrupts}))+?)\n {{0,3}}(=+|-+) *(?:\n+|$)"
    ))
});
// A line that `LHEADING` does not read over.
pub(crate) static LHEADING_STOP: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^(?:[{WS}]*?\n|{}|{DOT}*[\r\x{{2028}}\x{{2029}}])",
        lheading_interrupts()
    ))
});
pub(crate) static PARAGRAPH: LazyLock<Regex> =
    LazyLock::new(|| re_unlimited(&format!("^{}", paragraph_body(true))));
pub(crate) static BLOCKQUOTE: LazyLock<Regex> = LazyLock::new(|| {
    re_unlimited(&format!(
        r"^( {{0,3}}> ?({}|[^\n]*)(?:\n|$))+",
        paragraph_body(false)
    ))
});
pub(crate) static LIST: LazyLock<Regex> =
    LazyLock::new(|| re(r"^( {0,3}(?:[*+-]|[0-9]{1,9}[.)]))([ \t][^\n]+?)?(?:\n|$)"));
pub(crate) static HTML: LazyLock<Regex> = LazyLock::new(|| {
    let attribute = format!(
        r#" +[a-zA-Z:_][A-Za-z0-9_.:-]*(?: *= *"[^"\n]*"| *= *'[^'\n]*'| *= *[^{WS}"'=<>`]+)?"#
    );
    re_unlimited(&format!(
        r"(?i)^ {{0,3}}(?:<(script|pre|style|textarea)[{WS}>][\s\S]*?(?:</\1>[^\n]*(?:\n+|$)|$)|<!--(?:-?>|[\s\S]*?(?:-->|$))[^\n]*(\n+|$)|<\?[\s\S]*?(?:\?>\n*|$)|<![A-Z][\s\S]*?(?:>\n*|$)|<!\[CDATA\[[\s\S]*?(?:\]\]>\n*|$)|</?({TAG})(?: +|\n|/?>)[\s\S]*?(?:(?:\n[ \t]*)+\n|$)|<(?!script|pre|style|textarea)([a-z][A-Za-z0-9_-]*)(?:{attribute})*? */?>(?=[ \t]*(?:\n|$))[\s\S]*?(?:(?:\n[ \t]*)+\n|$)|</(?!script|pre|style|textarea)[a-z][A-Za-z0-9_-]*[{WS}]*>(?=[ \t]*(?:\n|$))[\s\S]*?(?:(?:\n[ \t]*)+\n|$))"
    ))
});

fn block_label() -> String {
    format!(r"(?![{WS}]*\])(?:\\[\s\S]|[^\[\]\\])+")
}

pub(crate) static DEF: LazyLock<Regex> = LazyLock::new(|| {
    re_unlimited(&format!(
        r#"^ {{0,3}}\[({label})\]: *(?:\n[ \t]*)?([^<{WS}][^{WS}]*|<{DOT}*?>)(?:(?: +(?:\n[ \t]*)?| *\n[ \t]*)((?:"(?:\\"?|[^"\\])*"|'[^'\n]*(?:\n[^'\n]+)*\n?'|\([^()]*\))))? *(?:\n+|$)"#,
        label = block_label(),
    ))
});
pub(crate) static TABLE: LazyLock<Regex> =
    LazyLock::new(|| re_unlimited(&format!("^{}", gfm_table_body())));
// The delimiter row of `TABLE`.
pub(crate) static TABLE_DELIMITER: LazyLock<Regex> =
    LazyLock::new(|| re(r"^ {0,3}(?:\| *)?:?-+:? *(?:\| *:?-+:? *)*(?:\| *)?$"));
pub(crate) static TEXT: LazyLock<Regex> = LazyLock::new(|| re(r"^[^\n]+"));

// Inline grammar.
// Alternatives share one leading `^`: fancy_regex searches `^a|^b` from every position.

const PUNCT: &str = r"[\p{P}\p{S}]";

pub(crate) static ESCAPE: LazyLock<Regex> =
    LazyLock::new(|| re(r##"^\\([!"#$%&'()*+,\-./:;<=>?@\[\]\\^_`{|}~])"##));
pub(crate) static TAG_RULE: LazyLock<Regex> = LazyLock::new(|| {
    let attribute = format!(
        r#"[{WS}]+[a-zA-Z:_][A-Za-z0-9_.:-]*(?:[{WS}]*=[{WS}]*"[^"]*"|[{WS}]*=[{WS}]*'[^']*'|[{WS}]*=[{WS}]*[^{WS}"'=<>`]+)?"#
    );
    re(&format!(
        r"^(?:<!--(?:-?>|[\s\S]*?-->)|</[a-zA-Z][A-Za-z0-9_:-]*[{WS}]*>|<[a-zA-Z][A-Za-z0-9_-]*(?:{attribute})*?[{WS}]*/?>|<\?[\s\S]*?\?>|<![a-zA-Z]+[{WS}][\s\S]*?>|<!\[CDATA\[[\s\S]*?\]\]>)"
    ))
});
// What follows an inline link's address: its title and `)`.
pub(crate) static LINK_TAIL: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"^(?:(?:[ \t]+(?:\n[ \t]*)?|\n[ \t]*)("(?:\\"?|[^"\\])*"|'(?:\\'?|[^'\\])*'|\((?:\\\)?|[^)\\])*\)))?[{WS}]*\)"#
    ))
});
// What may stand before an opening `*`, `_` or `~` that punctuation follows.
pub(crate) static BEFORE_PUNCTUATED: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^(?![*_])[{WS}\p{{P}}\p{{S}}]")));
pub(crate) static ANY_PUNCTUATION: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"\\({PUNCT})")));
// marked's `blockSkip` without its code spans, which `mask` hides first.
pub(crate) static BLOCK_SKIP: LazyLock<Regex> = LazyLock::new(|| {
    re(r"\[[^\[\]`]*?\]\((?:\\[\s\S]|[^\\\(\)]|\((?:\\[\s\S]|[^\\\(\)])*\))*\)|<(?! )[^<>]*?>")
});
pub(crate) static AUTOLINK: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^<([a-zA-Z][a-zA-Z0-9+.\-]{{1,31}}:[^{WS}\x00-\x1f<>]*|[a-zA-Z0-9.!#$%&'*+/=?^_`{{|}}~\-]+(@)[a-zA-Z0-9](?:[a-zA-Z0-9\-]{{0,61}}[a-zA-Z0-9])?(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9\-]{{0,61}}[a-zA-Z0-9])?)+(?![\-_]))>"
    ))
});
pub(crate) static URL: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^(?:((?:[hH][tT][tT][pP][sS]?|[fF][tT][pP])://|www\.)(?:[a-zA-Z0-9\-]+\.?)+[^{WS}<]*|[A-Za-z0-9._+\-]+(@){MAIL_HOST})"
    ))
});
const MAIL_HOST: &str = r"[a-zA-Z0-9_\-]+(?:\.[a-zA-Z0-9_\-]*[a-zA-Z0-9])+(?![\-_])";
// What follows the name in a mail address `URL` reads.
pub(crate) static MAIL_ADDRESS_END: LazyLock<Regex> =
    LazyLock::new(|| re(&format!("^@{MAIL_HOST}")));
pub(crate) static ANY_LINE: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"\n{DOT}*\n")));
