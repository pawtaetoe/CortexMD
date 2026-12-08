// A page's body as a flat list of blocks for the read-only view (`crate::blocks` makes it
// from md-codec's document), so the window draws it in a lazy list.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Paragraph,
    Heading,
    Bullet,
    Numbered,
    Task,
    Code,
    // A callout's first line: its kind's name or its title.
    CalloutTitle,
    // A toggle's summary; its content follows, indented.
    Toggle,
    Rule,
    Math,
    Embed,
    TableRow,
}

// A quote's or callout's bar down the block's left; `callout` names the callout's kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rail {
    pub callout: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub code: bool,
    pub math: bool,
    // A web link's address.
    pub link: Option<String>,
    // A `[[page link]]`'s target.
    pub page_link: Option<String>,
}

// One block. Fields beyond `kind` and `spans` mean something only for some kinds:
// - `level`: a heading's, 1 to 6.
// - `number`: a numbered item's.
// - `checked`: a task's.
// - `language`: a code block's; a callout title's kind.
// - `cells`, `header`: a table row's cells as plain text, and whether it heads the table.
// - `indent`: list nesting; `rails`: the quotes and callouts holding it, outermost first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub spans: Vec<Span>,
    pub level: u8,
    pub number: i64,
    pub checked: bool,
    pub language: String,
    pub cells: Vec<String>,
    pub header: bool,
    pub indent: u32,
    pub rails: Vec<Rail>,
}

// A page as the window shows it; `title` from its frontmatter, None to keep the listed one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageDoc {
    pub path: String,
    pub title: Option<String>,
    pub blocks: Vec<Block>,
}
