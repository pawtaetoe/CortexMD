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
const FENCES_INTERRUPT: &str = r" {0,3}(?:`{3,}(?=[^`\n]*\n)|~{3,})[^\n]*\n";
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

pub(crate) static NEWLINE: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:[ \t]*(?:\n|$))+"));
pub(crate) static BLOCK_CODE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^((?: {4}| {0,3}\t)[^\n]+(?:\n(?:[ \t]*(?:\n|$))*)?)+"));
pub(crate) static FENCES: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^ {0,3}(`{3,}(?=[^`\n]*(?:\n|$))|~{3,})([^\n]*)(?:\n|$)(?:|([\s\S]*?)(?:\n|$))(?: {0,3}\1[~`]* *(?=\n|$)|$)",
    )
});
pub(crate) static HR: LazyLock<Regex> = LazyLock::new(|| re(&format!("^{}", hr_body())));
pub(crate) static HEADING: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^ {{0,3}}(#{{1,6}})(?=[{WS}]|$)({DOT}*)(?:\n+|$)"
    ))
});
// Unlimited, as are PARAGRAPH and TABLE: each line's lookahead counts as backtracks.
// The default limit gave up near 70,000 lines, splitting the block slowly.
pub(crate) static LHEADING: LazyLock<Regex> = LazyLock::new(|| {
    let interrupts = format!(
        r"{bull} |(?: {{4}}| {{0,3}}\t)| {{0,3}}(?:`{{3,}}|~{{3,}})| {{0,3}}>| {{0,3}}#{{1,6}}| {{0,3}}<[^\n>]+>\n| {{0,3}}\|?(?:[:\- ]*\|)+[:\- ]*\n",
        bull = r" {0,3}(?:[*+-]|[0-9]{1,9}[.)])",
    );
    re_unlimited(&format!(
        r"^(?!{interrupts})((?:(?>{DOT}+)|\n(?![{WS}]*?\n|{interrupts}))+?)\n {{0,3}}(=+|-+) *(?:\n+|$)"
    ))
});
pub(crate) static PARAGRAPH: LazyLock<Regex> =
    LazyLock::new(|| re_unlimited(&format!("^{}", paragraph_body(true))));
pub(crate) static BLOCKQUOTE: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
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
    re(&format!(
        r"(?i)^ {{0,3}}(?:<(script|pre|style|textarea)[{WS}>][\s\S]*?(?:</\1>[^\n]*\n+|$)|<!--(?:-?>|[\s\S]*?(?:-->|$))[^\n]*(\n+|$)|<\?[\s\S]*?(?:\?>\n*|$)|<![A-Z][\s\S]*?(?:>\n*|$)|<!\[CDATA\[[\s\S]*?(?:\]\]>\n*|$)|</?({TAG})(?: +|\n|/?>)[\s\S]*?(?:(?:\n[ \t]*)+\n|$)|<(?!script|pre|style|textarea)([a-z][A-Za-z0-9_-]*)(?:{attribute})*? */?>(?=[ \t]*(?:\n|$))[\s\S]*?(?:(?:\n[ \t]*)+\n|$)|</(?!script|pre|style|textarea)[a-z][A-Za-z0-9_-]*[{WS}]*>(?=[ \t]*(?:\n|$))[\s\S]*?(?:(?:\n[ \t]*)+\n|$))"
    ))
});

fn block_label() -> String {
    format!(r"(?![{WS}]*\])(?:\\[\s\S]|[^\[\]\\])+")
}

pub(crate) static DEF: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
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
const GFM_PUNCT: &str = r"(?!~)[\p{P}\p{S}]";

fn inline_label() -> &'static str {
    r"(?:\[(?:\\[\s\S]|[^\[\]\\])*\]|\\[\s\S]|`+(?!`)[^`]*?`+(?!`)|``+(?=\])|[^\[\]\\`])*?"
}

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
pub(crate) static LINK: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"^!?\[({label})\]\([{WS}]*(<(?:\\{DOT}|[^\n<>\\])+>|[^ \t\n\x00-\x1f]*)(?:(?:[ \t]+(?:\n[ \t]*)?|\n[ \t]*)("(?:\\"?|[^"\\])*"|'(?:\\'?|[^'\\])*'|\((?:\\\)?|[^)\\])*\)))?[{WS}]*\)"#,
        label = inline_label(),
    ))
});
pub(crate) static REFLINK: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^!?\[({})\]\[({})\]",
        inline_label(),
        block_label()
    ))
});
pub(crate) static NOLINK: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^!?\[({})\](?:\[\])?", block_label())));
pub(crate) static REFLINK_SEARCH: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"!?\[({label})\]\[({block})\]|!?\[({block})\](?:\[\])?(?!\()",
        label = inline_label(),
        block = block_label(),
    ))
});
pub(crate) static EM_STRONG_LDELIM: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"^(?:\*+(?:((?!\*){GFM_PUNCT})|([^{WS}*]))?|_+(?:((?!_){GFM_PUNCT})|([^{WS}_]))?)"
    ))
});
pub(crate) static EM_STRONG_RDELIM_AST: LazyLock<Regex> = LazyLock::new(|| {
    let not_punct_space = format!(r"(?:[^{WS}\p{{P}}\p{{S}}]|~)");
    let punct_space = format!(r"(?!~)[{WS}\p{{P}}\p{{S}}]");
    let punct = GFM_PUNCT;
    re(&format!(
        r"^[^_*]*?__[^_*]*?\*[^_*]*?(?=__)|[^*]+(?=[^*])|(?!\*){punct}(\*+)(?=[{WS}]|$)|{nps}(\*+)(?!\*)(?=(?:{ps})|$)|(?!\*){ps}(\*+)(?={nps})|[{WS}](\*+)(?!\*)(?={punct})|(?!\*){punct}(\*+)(?!\*)(?={punct})|{nps}(\*+)(?={nps})",
        nps = not_punct_space,
        ps = punct_space,
    ))
});
pub(crate) static EM_STRONG_RDELIM_UND: LazyLock<Regex> = LazyLock::new(|| {
    let not_punct_space = format!(r"[^{WS}\p{{P}}\p{{S}}]");
    let punct_space = format!(r"[{WS}\p{{P}}\p{{S}}]");
    let punct = PUNCT;
    re(&format!(
        r"^[^_*]*?\*\*[^_*]*?_[^_*]*?(?=\*\*)|[^_]+(?=[^_])|(?!_){punct}(_+)(?=[{WS}]|$)|{nps}(_+)(?!_)(?=(?:{ps})|$)|(?!_){ps}(_+)(?={nps})|[{WS}](_+)(?!_)(?={punct})|(?!_){punct}(_+)(?!_)(?={punct})",
        nps = not_punct_space,
        ps = punct_space,
    ))
});
pub(crate) static PUNCTUATION: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^((?![*_])[{WS}\p{{P}}\p{{S}}])")));
pub(crate) static DEL_LDELIM: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^~~?(?:((?!~){PUNCT})|[^{WS}~])")));
pub(crate) static DEL_RDELIM: LazyLock<Regex> = LazyLock::new(|| {
    let not_punct_space = format!(r"[^{WS}\p{{P}}\p{{S}}]");
    let punct_space = format!(r"[{WS}\p{{P}}\p{{S}}]");
    let punct = PUNCT;
    re(&format!(
        r"^[^~]+(?=[^~])|(?!~){punct}(~~?)(?=[{WS}]|$)|{nps}(~~?)(?!~)(?=(?:{ps})|$)|(?!~){ps}(~~?)(?={nps})|[{WS}](~~?)(?!~)(?={punct})|(?!~){punct}(~~?)(?!~)(?={punct})|{nps}(~~?)(?={nps})",
        nps = not_punct_space,
        ps = punct_space,
    ))
});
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
        r"^(?:((?:[hH][tT][tT][pP][sS]?|[fF][tT][pP])://|www\.)(?:[a-zA-Z0-9\-]+\.?)+[^{WS}<]*|[A-Za-z0-9._+\-]+(@)[a-zA-Z0-9_\-]+(?:\.[a-zA-Z0-9_\-]*[a-zA-Z0-9])+(?![\-_]))"
    ))
});
pub(crate) static BACKPEDAL: LazyLock<Regex> = LazyLock::new(|| {
    re(r#"(?:[^?!.,:;*_'"~()&]+|\([^)]*\)|&(?![a-zA-Z0-9]+;$)|[?!.,:;*_'"~)]+(?!$))+"#)
});
pub(crate) static BR: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^( {{2,}}|\\)\n(?![{WS}]*$)")));
pub(crate) static CODESPAN: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(`+)([^`]|[^`][\s\S]*?[^`])\1(?!`)"));
// - `\b_` is left out: `_` is already in the stop class beside it.
// - Unlimited: the default limit dropped text runs over about 300 KB.
pub(crate) static INLINE_TEXT: LazyLock<Regex> = LazyLock::new(|| {
    let email = r"[a-zA-Z0-9.!#$%&'*+/=?_`{|}~\-]";
    re_unlimited(&format!(
        r"^([`~]+|[^`~])(?:(?= {{2,}}\n)|(?={email}+@)|[\s\S]*?(?:(?=[\\<!\[`*~_]|[hH][tT][tT][pP][sS]?|[fF][tT][pP]://|www\.|$)|[^ ](?= {{2,}}\n)|[^a-zA-Z0-9.!#$%&'*+/=?_`{{|}}~\-](?={email}+@)))"
    ))
});
pub(crate) static ANY_LINE: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"\n{DOT}*\n")));
