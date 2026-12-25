// Port of marked v17's lexer as the JS codec configures it: GFM, plus the
// CortexMD and Tiptap tokenizer extensions in the order marked runs them.

mod ahead;
mod block;
mod delimiters;
mod details;
mod extensions;
mod inline;
mod link;
mod markers;
pub(crate) mod rules;
mod table_header;

pub(crate) use ahead::NextMatch;
pub(crate) use block::opens_table;
pub(crate) use extensions::{FENCE_LINE, HEADING_LINE, TASK_START};
pub(crate) use inline::{autolink_address, closing_tags, starts_inline_link};
pub(crate) use link::Labels;
use link::bare_label;
pub(crate) use markers::{ListMarkers, MarkerLine, marker_at, marker_line, starts_item};

use block::BlockPass;

use std::cell::{Cell as Slot, RefCell};
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;

use crate::js::{self, test};
use crate::meter;

// A token list shared by reference, as JS arrays are: inline tokens fill in later.
pub(crate) type Shared = Rc<RefCell<Vec<Token>>>;

pub(crate) fn shared(mut tokens: Vec<Token>) -> Shared {
    tokens.shrink_to_fit();
    Rc::new(RefCell::new(tokens))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    #[default]
    Space,
    Code,
    Heading,
    Hr,
    Blockquote,
    List,
    ListItem,
    Html,
    Def,
    Table,
    Paragraph,
    Text,
    Escape,
    Link,
    Image,
    Strong,
    Em,
    Codespan,
    Br,
    Del,
    Checkbox,
    // Extension tokens.
    FileEmbed,
    Details,
    Callout,
    BlockMath,
    TaskList,
    TaskItem,
    ReviewHighlight,
    Wikilink,
    InlineMath,
    Underline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Align {
    Left,
    Right,
    Center,
}

thread_local! {
    // The list of every token without any, as most are.
    static NO_TOKENS: Shared = shared(Vec::new());
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Cell {
    pub tokens: Shared,
}

// A piece of a text. A long text has one for every few bytes, so what few kinds have is apart.
#[derive(Debug)]
pub(crate) struct Token {
    pub kind: Kind,
    // Of a list and its items.
    pub ordered: bool,
    pub loose: bool,
    pub task: bool,
    pub checked: Option<bool>,
    // Of HTML.
    pub block: bool,
    // Of a heading, or how many containers a list is in.
    pub depth: usize,
    pub raw: String,
    pub text: String,
    pub tokens: Shared,
    details: Option<Box<Details>>,
}

// What only some kinds of token have.
#[derive(Clone, Debug, Default)]
pub(crate) struct Details {
    // Lists.
    pub items: Vec<Token>,
    pub start: Option<i64>,
    pub type_marker: Option<String>,
    // Code, or the `source` of what is too much to show.
    pub lang: Option<String>,
    pub source: bool,
    // Links.
    pub href: String,
    pub title: Option<String>,
    // Of a definition, and of a reference to one.
    pub uses: Option<SharedUses>,
    // Tables.
    pub header: Vec<Cell>,
    pub align: Vec<Option<Align>>,
    pub rows: Vec<Vec<Cell>>,
    pub widths: Option<Vec<Option<f64>>>,
    // Extension attributes.
    pub callout_kind: String,
    pub latex: String,
    pub target: String,
    pub alias: Option<String>,
    pub src: String,
    pub name: Option<String>,
    pub comment_id: String,
    pub summary: Option<Shared>,
    pub nested_tokens: Option<Vec<Token>>,
}

const NO_DETAILS: &Details = &Details {
    items: Vec::new(),
    start: None,
    type_marker: None,
    lang: None,
    source: false,
    href: String::new(),
    title: None,
    uses: None,
    header: Vec::new(),
    align: Vec::new(),
    rows: Vec::new(),
    widths: None,
    callout_kind: String::new(),
    latex: String::new(),
    target: String::new(),
    alias: None,
    src: String::new(),
    name: None,
    comment_id: String::new(),
    summary: None,
    nested_tokens: None,
};

impl Deref for Token {
    type Target = Details;

    fn deref(&self) -> &Details {
        self.details.as_deref().unwrap_or(NO_DETAILS)
    }
}

impl DerefMut for Token {
    fn deref_mut(&mut self) -> &mut Details {
        self.details.get_or_insert_with(|| {
            meter::charge(size_of::<Details>());
            Box::default()
        })
    }
}

impl Clone for Token {
    fn clone(&self) -> Self {
        meter::charge(size_of::<Self>() + self.raw.len() + self.text.len());
        Self {
            raw: self.raw.clone(),
            text: self.text.clone(),
            tokens: self.tokens.clone(),
            details: self.details.clone(),
            ..*self
        }
    }
}

impl Token {
    pub(crate) fn new(kind: Kind, raw: impl Into<String>) -> Self {
        let raw = raw.into();
        // With its text, and what a growing list of tokens keeps free.
        meter::charge(2 * (size_of::<Self>() + raw.len()));
        Self {
            kind,
            ordered: false,
            loose: false,
            task: false,
            checked: None,
            block: false,
            depth: 0,
            raw,
            text: String::new(),
            tokens: NO_TOKENS.with(Shared::clone),
            details: None,
        }
    }

    // Puts `token` before the others in this one.
    fn lead_with(&mut self, token: Self) {
        if NO_TOKENS.with(|none| Rc::ptr_eq(none, &self.tokens)) {
            self.tokens = shared(vec![token]);
        } else {
            self.tokens.borrow_mut().insert(0, token);
        }
    }

    // How references to a definition are saved, as far as known.
    pub(crate) fn saved_uses(&self) -> Uses {
        self.uses
            .as_ref()
            .map(|uses| uses.get())
            .unwrap_or_default()
    }

    // Whether this list item is a task's, by its source.
    pub(crate) fn is_task_item(&self) -> bool {
        let source = if self.raw.is_empty() {
            &self.text
        } else {
            &self.raw
        };
        test(&TASK_START, source)
    }

    // Whether this list has both tasks and other items.
    pub(crate) fn is_mixed(&self) -> bool {
        let mut tasks = self.items.iter().map(Self::is_task_item);
        let first = tasks.next();
        tasks.any(|is_task| Some(is_task) != first)
    }
}

// How references to a definition are saved, known once all inline text is read.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Uses {
    // With the address in place, so the definition can go.
    pub as_inline_link: bool,
    // As a reference, which needs the definition.
    pub as_written: bool,
    // Never with the address in place, which would write too much of it.
    pub too_long: bool,
}

pub(crate) type SharedUses = Rc<Slot<Uses>>;

#[derive(Clone, Debug, Default)]
pub(crate) struct LinkDef {
    pub href: String,
    pub title: Option<String>,
    pub uses: SharedUses,
}

impl LinkDef {
    // The text a link holds in place of a reference.
    fn length(&self) -> usize {
        js::utf16_len(&self.href) + self.title.as_deref().map_or(0, js::utf16_len)
    }
}

// Most text references to one definition may take up when saved as inline links.
// Past it they stay references, or a small hostile note would grow without bound.
const MAX_LINKED_TEXT: usize = 100_000;

// Nesting levels lexed as containers; deeper content stays plain text.
// Bounds recursion so hostile files cannot overflow the stack.
pub(crate) const MAX_NESTING: usize = 100;

// Lexer state, one per parse, as marked keeps it.
pub(crate) struct Lexer {
    pub top: bool,
    // Container levels currently open (block passes and nested lists).
    depth: usize,
    in_link: bool,
    // Whether the source is a list item's lexed before, whose definitions are known.
    rereads: bool,
    // Whether the next block pass stops after one token.
    only_first: bool,
    use_extensions: bool,
    queue: Vec<(String, Shared)>,
    links: HashMap<String, LinkDef>,
}

// What `text` takes in a lexer's queue.
fn queued_size(text: &str) -> usize {
    2 * (size_of::<(String, Shared)>() + text.len())
}

// Whether `src` may hold a tag that makes what follows it a link.
fn opens_tag_link(src: &str) -> bool {
    src.match_indices("<").any(|(at, _)| {
        matches!(
            src.as_bytes().get(at + 1..at + 3),
            Some([b'a' | b'A', b' ' | b'\n' | b'\t'])
        )
    })
}

impl Default for Lexer {
    fn default() -> Self {
        Self::new()
    }
}

impl Lexer {
    pub(crate) fn new() -> Self {
        Self::with_extensions(true)
    }

    fn with_extensions(use_extensions: bool) -> Self {
        Self {
            top: true,
            depth: 0,
            in_link: false,
            rereads: false,
            only_first: false,
            use_extensions,
            queue: Vec::new(),
            links: HashMap::new(),
        }
    }

    // `lexer.lex`: block tokens, then the queued inline tokens.
    pub(crate) fn lex(&mut self, src: &str) -> Vec<Token> {
        let src = src.replace("\r\n", "\n").replace('\r', "\n");
        let mut tokens = Vec::new();
        self.block_tokens(&src, &mut tokens, false);
        self.depth = 0;
        if !self.rereads {
            self.note_long_definitions(&src);
        }
        let queue = std::mem::take(&mut self.queue);
        self.fill(queue);
        tokens
    }

    // Reads the inline tokens of each text in `queue`.
    fn fill(&mut self, queue: Vec<(String, Shared)>) {
        for (text, target) in queue {
            meter::release(queued_size(&text));
            // Text of a dropped token, read again in another, must not count as using links.
            if Rc::strong_count(&target) == 1 {
                continue;
            }
            let mut lexed = self.inline_tokens(&text);
            let mut target = target.borrow_mut();
            target.reserve_exact(lexed.len());
            target.append(&mut lexed);
        }
    }

    // `lex` for a text whose blocks stand on their own: hands each to `each`, with a lexer for what
    // is in it and whether another follows, once the next one starts. `each` returns the memory
    // still held for the blocks so far if that is no longer all. Returns false, at any point, for
    // a text where one block says how others read: by a definition, or by a tag that opens a link
    // and does not end it.
    pub(crate) fn lex_apart(
        src: &str,
        mut each: impl FnMut(&mut Self, &[Token], bool) -> Option<usize>,
    ) -> bool {
        let src = src.replace("\r\n", "\n").replace('\r', "\n");
        let (mut blocks, mut inline) = (Self::new(), Self::new());
        let mut pass = BlockPass::new(&src, false);
        let mut tokens = Vec::new();
        blocks.depth = 1;
        loop {
            let (count, queued, held) = (tokens.len(), blocks.queue.len(), meter::held());
            let goes_on = blocks.next_block(&mut pass, &mut tokens, "");
            if !blocks.links.is_empty() || tokens.last().is_some_and(|t| t.kind == Kind::Def) {
                return false;
            }
            // The last block may still go on, and space belongs to the one before.
            let starts = tokens.len() > count && tokens[count].kind != Kind::Space;
            if goes_on && !(starts && count > 0) {
                continue;
            }
            let (last, rest) = if goes_on {
                (tokens.split_off(count), blocks.queue.split_off(queued))
            } else {
                Default::default()
            };
            inline.fill(std::mem::replace(&mut blocks.queue, rest));
            let left_open = inline.in_link;
            let kept = each(&mut inline, &tokens, goes_on);
            if let Some(kept) = kept {
                meter::hold_only(kept + meter::held() - held);
            }
            if left_open || inline.in_link || !inline.links.is_empty() {
                return false;
            }
            if !goes_on {
                return true;
            }
            tokens = last;
        }
    }

    // Where each top-level block of `src` starts, without reading the text in them; `None` where
    // one says how others read.
    pub(crate) fn block_starts(src: &str) -> Option<Vec<usize>> {
        if src.contains('\r') || opens_tag_link(src) {
            return None;
        }
        let mut lexer = Self::new();
        let mut pass = BlockPass::new(src, false);
        let (mut starts, mut tokens) = (Vec::new(), Vec::new());
        lexer.depth = 1;
        loop {
            let at = src.len() - pass.left();
            let count = tokens.len();
            let goes_on = lexer.next_block(&mut pass, &mut tokens, "");
            if !lexer.links.is_empty() || tokens.last().is_some_and(|t| t.kind == Kind::Def) {
                return None;
            }
            if tokens.get(count).is_some_and(|t| t.kind != Kind::Space) {
                starts.push(at);
            }
            // The last block may still go on.
            tokens.drain(..tokens.len().saturating_sub(1));
            lexer.queue.drain(..lexer.queue.len().saturating_sub(1));
            if !goes_on {
                return Some(starts);
            }
        }
    }

    // `lex` for the source of an item of a list in `depth` containers.
    pub(crate) fn reread(&mut self, src: &str, depth: usize) -> Vec<Token> {
        self.depth = depth;
        self.rereads = true;
        let tokens = self.lex(src);
        self.rereads = false;
        tokens
    }

    // Counts references in the text itself, so that saving changes no count.
    fn note_long_definitions(&self, src: &str) {
        let longest = self.links.values().map(LinkDef::length).max();
        if longest.unwrap_or(0) * src.matches('[').count() <= MAX_LINKED_TEXT {
            return;
        }
        let counts = Labels::new(src).counts();
        for (label, link) in &self.links {
            let count = counts.get(&bare_label(label)).copied().unwrap_or(0);
            if link.length() * count > MAX_LINKED_TEXT {
                link.uses.set(Uses {
                    too_long: true,
                    ..link.uses.get()
                });
            }
        }
    }

    // The labels of the definitions in `src`.
    pub(crate) fn definition_labels(mut self, src: &str) -> impl Iterator<Item = String> {
        self.lex(src);
        self.links.into_keys()
    }

    // `lexer.inline`: queues `src` to fill `tokens` after the block pass.
    fn queue_inline(&mut self, src: &str) -> Shared {
        meter::charge(queued_size(src));
        let tokens = shared(Vec::new());
        self.queue.push((src.to_string(), tokens.clone()));
        tokens
    }

    // Past `MAX_NESTING`, containers are not opened.
    fn too_deep(&self) -> bool {
        self.depth > MAX_NESTING
    }

    // The block helper extensions get: keeps `top` as it was.
    fn helper_block_tokens(&mut self, src: &str) -> Vec<Token> {
        let was_top = self.top;
        let mut tokens = Vec::new();
        self.block_tokens(src, &mut tokens, false);
        self.top = was_top;
        tokens
    }
}
