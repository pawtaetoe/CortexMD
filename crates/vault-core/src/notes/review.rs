// Agent review annotations (docs/01 §4): `<mark data-c="cN">` anchors in a note's body, and one
// review block closing the file with an entry per open comment. Each operation takes the whole
// file and returns it changed, so the vault commits it as one compare-and-swap write.
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use serde::Deserialize;
use uuid::Uuid;

use crate::error::{Result, VaultError};
use crate::index::code::{
    MIN_FENCE, code_free_lines, ends_in_code, fence_start, inline_code_ranges,
};
use crate::index::links::{
    LineLink, every_line_link, line_links, note_line_links, wikilink_inners,
};
use crate::notes::envelope::{Envelope, REVIEW_END, REVIEW_START, stored_frontmatter};
use crate::notes::projection::{exposes_more, link_starts};
use crate::store::writer::normalize_text;

const MARK_OPEN: &str = "<mark data-c=\"";
const MARK_ID_END: &str = "\">";
const MARK_CLOSE: &str = "</mark>";
// A start marker no reader takes for one: a space more, so the words stay readable.
const BROKEN_START: &str = "<!-- cortex-review: start -->";
const BLOCK_HEADING: &str = "## Agent Review";
const ENTRY_OPEN: &str = "### [";
const MODE_OPEN: &str = " (`mode: ";
const AGENT: &str = "Agent";
const USER: &str = "User";
// Under a comment, its id. Files from before comments had ids hold none, and older versions
// skip the line.
const COMMENT_ID_OPEN: &str = "<!-- cortex-comment:";
const COMMENT_ID_CLOSE: &str = " -->";
const MAX_COMMENT_ID_LEN: usize = 32;
// Starts an id worked out from what a comment says, for one written before comments had ids.
const DERIVED_ID: char = 'o';
const DIFF_OPEN: &str = "```diff";
const DIFF_CLOSE: &str = "```";
// Takes no room and is no space to Markdown.
const UNSEEN_SPACE: char = '\u{200B}';
// Quote characters an entry's title keeps.
const TITLE_CHARS: usize = 60;
// Most times the page is read to find a chosen place, far more than halving a page takes.
const MAX_PLACE_TRIES: usize = 64;
// Ends a cut title.
const CUT: &str = "…";
// The title of a thread on the whole page, which marks no passage. A passage's title is
// always in curly quotes, so the two never meet.
pub const PAGE_THREAD_TITLE: &str = "On the page";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewMode {
    CommentOnly,
    Suggest,
}

impl ReviewMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CommentOnly => "comment_only",
            Self::Suggest => "suggest",
        }
    }
}

// A passage an agent comments on, and in suggest mode the text it proposes in its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Annotation {
    pub quote: String,
    pub comment: String,
    pub suggestion: Option<String>,
}

// A suggested change: the passage as quoted, and the text proposed for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub old: String,
    pub new: String,
}

// One open comment of a review block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewEntry {
    pub id: String,
    pub title: String,
    pub mode: ReviewMode,
    pub comment: String,
    pub suggestion: Option<Suggestion>,
    pub replies: Vec<String>,
}

// A `<mark data-c="id">` in a body: `span` covers the tags, `inner` the passage.
struct Mark {
    id: String,
    span: Range<usize>,
    inner: Range<usize>,
}

// An entry of a review block, from its `### [cN]` line up to the next entry or the end marker.
struct EntrySpan {
    id: String,
    range: Range<usize>,
}

// The open comments of a review block, in file order.
pub fn review_entries(review: &str) -> Vec<ReviewEntry> {
    entry_spans(review)
        .into_iter()
        .map(|span| parse_entry(&review[span.range]))
        .collect()
}

// The open threads of a review block in file order, each comment with its writer.
pub fn review_threads(review: &str) -> Vec<Thread> {
    entry_spans(review)
        .into_iter()
        .filter_map(|span| {
            let entry = &review[span.range];
            let title = entry.lines().next().and_then(parse_heading)?.1.to_owned();
            Some(Thread {
                id: span.id,
                title,
                comments: thread_comments(entry)
                    .into_iter()
                    .map(|said| said.comment)
                    .collect(),
            })
        })
        .collect()
}

// How many open threads an agent started: a suggestion, or its comment first.
pub fn agent_thread_count(review: &str) -> usize {
    entry_spans(review)
        .into_iter()
        .map(|span| &review[span.range])
        .filter(|entry| {
            entry
                .lines()
                .next()
                .is_some_and(|heading| heading.contains("status: open"))
        })
        .filter(|entry| {
            parse_entry(entry).suggestion.is_some()
                || thread_comments(entry)
                    .first()
                    .is_some_and(|said| said.comment.writer == AGENT)
        })
        .count()
}

// Marks each annotation's quote and adds its entry to the review block, numbering past every
// id the file already uses; returns the file and the ids given, in order. All or nothing.
pub fn add_review(
    path: &str,
    text: &str,
    mode: ReviewMode,
    annotations: &[Annotation],
) -> Result<(String, Vec<String>)> {
    let annotations: Vec<_> = annotations.iter().map(|one| (one, None)).collect();
    add_entries(path, text, mode, &annotations, &says(path, AGENT)?)
}

// A comment in a thread: who wrote it (`Agent`, `User` or a person's user name) and what.
// `id` stays its own however the thread around it changes, and is never given out again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadComment {
    pub id: String,
    pub writer: String,
    pub text: String,
}

// A review thread as people comment on it (docs/06 §10, comments).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: String,
    pub title: String,
    pub comments: Vec<ThreadComment>,
}

// Which of the places a page shows a passage at was chosen: the `nth`, from 0, `of` them all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Place {
    pub nth: usize,
    pub of: usize,
}

// Starts a thread on `quote` with `writer`'s comment; the file and the thread's id. A blank
// `quote` starts one on the whole page, titled `PAGE_THREAD_TITLE`, marking nothing. Without
// its `place`, `quote` must be found once.
pub fn start_thread(
    path: &str,
    text: &str,
    (quote, place): (&str, Option<Place>),
    writer: &str,
    comment: &str,
) -> Result<(String, String)> {
    let says = says(path, writer)?;
    if quote.trim().is_empty() {
        let (file, id) = start_page_thread(path, text, comment, &says)?;
        return Ok((with_new_comment_id(path, &file, &id)?, id));
    }
    let annotation = Annotation {
        quote: quote.to_owned(),
        comment: comment.to_owned(),
        suggestion: None,
    };
    let (file, ids) = add_entries(
        path,
        text,
        ReviewMode::CommentOnly,
        &[(&annotation, place)],
        &says,
    )?;
    let id = ids.into_iter().next().unwrap_or_default();
    Ok((with_new_comment_id(path, &file, &id)?, id))
}

fn start_page_thread(
    path: &str,
    text: &str,
    comment: &str,
    says: &str,
) -> Result<(String, String)> {
    if comment.trim().is_empty() {
        return Err(invalid(path, "each annotation needs a comment"));
    }
    if has_block_marker(comment) {
        return Err(invalid(
            path,
            "review text can't hold the review block's markers",
        ));
    }
    let envelope = Envelope::split(text);
    let id = format!(
        "c{}",
        next_id(&used_ids(
            envelope.body,
            envelope.review.unwrap_or_default()
        ))
    );
    let mut entry = heading(&id, PAGE_THREAD_TITLE, ReviewMode::CommentOnly);
    push_quoted(&mut entry, says, comment);
    let file = with_entries(
        envelope.frontmatter,
        envelope.body.to_owned(),
        envelope.review,
        &entry,
    );
    Ok((file, id))
}

// `writer`'s reply at the end of thread `id`.
pub fn reply_as(path: &str, text: &str, id: &str, writer: &str, reply: &str) -> Result<String> {
    let replied = append_reply(path, text, id, &says(path, writer)?, reply)?;
    with_new_comment_id(path, &replied, id)
}

// Thread `id` of a file, if it is still open.
pub fn thread(text: &str, id: &str) -> Option<Thread> {
    let review = Envelope::split(text).review?;
    review_threads(review)
        .into_iter()
        .find(|thread| thread.id == id)
}

// What deleting a comment came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommentDeletion {
    // The file without it.
    Deleted(String),
    // It, or its whole thread, was already gone; nothing changes.
    Gone,
    // Another writer's, so it stays.
    NotYours,
}

// Removes comment `comment` (its id) of thread `id`, which must be `writer`'s: a later reply
// becomes the first comment, and the last one takes the thread too. Those left keep their ids.
pub fn delete_comment(
    path: &str,
    text: &str,
    id: &str,
    comment: &str,
    writer: &str,
) -> Result<CommentDeletion> {
    let envelope = Envelope::split(text);
    let review = envelope.review.unwrap_or_default();
    let span = match find_entry(path, review, id) {
        Ok(span) => span,
        Err(VaultError::NotFound(_)) => return Ok(CommentDeletion::Gone),
        Err(error) => return Err(error),
    };
    let entry = &review[span.range.clone()];
    let comments = thread_comments(entry);
    let mut found = comments.iter().filter(|said| said.comment.id == comment);
    let Some(said) = found.next() else {
        return Ok(CommentDeletion::Gone);
    };
    if found.next().is_some() {
        // Only a hand-edited file repeats an id.
        return Err(invalid(
            path,
            "two comments share that id, so neither was deleted",
        ));
    }
    if said.comment.writer != writer {
        return Ok(CommentDeletion::NotYours);
    }
    if comments.len() == 1 {
        return dismiss_comment(path, text, id).map(CommentDeletion::Deleted);
    }
    let removed = said.lines.clone();
    let left = with_comment_ids(entry, &comments, Some(&removed));
    Ok(CommentDeletion::Deleted(with_entry(
        &envelope, review, span.range, &left,
    )))
}

// Whether `id` was worked out for a comment written before comments had ids.
pub fn is_derived_comment_id(id: &str) -> bool {
    id.starts_with(DERIVED_ID)
}

// Gives the newest comment of thread `id` a new id, and the others the ids they already
// answer to.
fn with_new_comment_id(path: &str, text: &str, id: &str) -> Result<String> {
    let envelope = Envelope::split(text);
    let review = envelope.review.unwrap_or_default();
    let span = find_entry(path, review, id)?;
    let entry = &review[span.range.clone()];
    let mut comments = thread_comments(entry);
    if let Some(newest) = comments.last_mut() {
        // Hex, so it never reads as a derived one.
        newest.comment.id = Uuid::new_v4().simple().to_string();
    }
    let entry = with_comment_ids(entry, &comments, None);
    Ok(with_entry(&envelope, review, span.range, &entry))
}

// `entry` without its `removed` lines, with an id line under each comment that has none.
fn with_comment_ids(entry: &str, comments: &[Said], removed: Option<&Range<usize>>) -> String {
    let mut out = String::with_capacity(entry.len());
    let mut copied = 0;
    for said in comments {
        if removed == Some(&said.lines) {
            out.push_str(&entry[copied..said.lines.start]);
            copied = said.lines.end;
        } else if !said.has_id_line {
            out.push_str(&entry[copied..said.lines.end]);
            copied = said.lines.end;
            if !out.ends_with('\n') {
                out.push('\n');
            }
            let id = &said.comment.id;
            out.push_str(&format!("{COMMENT_ID_OPEN}{id}{COMMENT_ID_CLOSE}\n"));
        }
    }
    out.push_str(&entry[copied..]);
    out
}

// The file of `envelope` with `entry` in place of the lines at `range` of its review block.
fn with_entry(envelope: &Envelope, review: &str, range: Range<usize>, entry: &str) -> String {
    [
        envelope.frontmatter.unwrap_or_default(),
        envelope.body,
        &review[..range.start],
        entry,
        &review[range.end..],
    ]
    .concat()
}

// `> **writer:** `, for a writer whose name can't break the entry's format: a user name, or
// a link holder's "Guest via link" or "<name> (guest via link)" (docs/06 §10).
fn says(path: &str, writer: &str) -> Result<String> {
    let fits = !writer.is_empty()
        && writer.trim() == writer
        && !writer.contains("  ")
        && writer
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ' | '(' | ')' | '\''));
    match fits {
        true => Ok(format!("> **{writer}:** ")),
        false => Err(invalid(path, "a comment's writer must be a user name")),
    }
}

// A comment of an entry, with the byte range of its lines, its id line included.
struct Said {
    comment: ThreadComment,
    // Its text as the file holds it, which derived ids are worked out from.
    written: String,
    lines: Range<usize>,
    has_id_line: bool,
}

// An entry's comments in order, each with its id: the one on its id line, or else derived.
// An id line right under no comment (its comment was cut by hand) is no one's.
fn thread_comments(entry: &str) -> Vec<Said> {
    let mut comments: Vec<Said> = Vec::new();
    let mut speaking = false;
    let mut in_diff = false;
    let mut offset = 0;
    for (index, raw) in entry.split_inclusive('\n').enumerate() {
        let line = raw.trim_end_matches(['\n', '\r']);
        let range = offset..offset + raw.len();
        offset += raw.len();
        if index == 0 {
            continue;
        }
        if in_diff || line.trim_end() == DIFF_OPEN {
            // The fence's own lines open and close it.
            in_diff = !in_diff || line.trim_end() != DIFF_CLOSE;
            speaking = false;
            continue;
        }
        if let Some((writer, text)) = speaker_line(line) {
            comments.push(Said {
                comment: ThreadComment {
                    id: String::new(),
                    writer: writer.to_owned(),
                    text: text.to_owned(),
                },
                written: text.to_owned(),
                lines: range,
                has_id_line: false,
            });
            speaking = true;
            continue;
        }
        match comments.last_mut().filter(|_| speaking) {
            Some(said) => {
                if let Some(text) = line.strip_prefix("> ").or((line == ">").then_some("")) {
                    said.comment.text.push('\n');
                    said.comment.text.push_str(unescaped(text));
                    said.written.push('\n');
                    said.written.push_str(text);
                    said.lines.end = range.end;
                    continue;
                }
                if let Some(id) = comment_id_line(line) {
                    said.comment.id = id.to_owned();
                    said.lines.end = range.end;
                    said.has_id_line = true;
                }
                speaking = false;
            }
            None => speaking = false,
        }
    }
    let heading = entry.lines().next().and_then(parse_heading);
    derive_ids(heading.map_or("", |(id, _, _)| id), &mut comments);
    comments
}

// The id on a comment's id line.
fn comment_id_line(line: &str) -> Option<&str> {
    line.trim_end()
        .strip_prefix(COMMENT_ID_OPEN)?
        .strip_suffix(COMMENT_ID_CLOSE)
        .filter(|id| {
            (1..=MAX_COMMENT_ID_LEN).contains(&id.len())
                && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

// Gives each comment with no id line the id its thread, writer, words and place among the
// same ones make, so every device reads the same id from the same file. The web view does
// the same (src/webview/noteText.js): change both together.
fn derive_ids(thread: &str, comments: &mut [Said]) {
    let mut taken: HashSet<String> = comments
        .iter()
        .filter(|said| said.has_id_line)
        .map(|said| said.comment.id.clone())
        .collect();
    let says: Vec<String> = comments
        .iter()
        .map(|said| {
            let words = without_link_targets(&said.written);
            format!("{thread}\n{}\n{words}", said.comment.writer)
        })
        .collect();
    for at in 0..comments.len() {
        if comments[at].has_id_line {
            continue;
        }
        let mut same = says[..at].iter().filter(|said| **said == says[at]).count();
        let id = loop {
            let id = derived_id(&format!("{}\n{same}", says[at]));
            if taken.insert(id.clone()) {
                break id;
            }
            same += 1;
        };
        comments[at].comment.id = id;
    }
}

// `text` with what `[[…]]` holds left out: a guest sees other links there than the owner.
fn without_link_targets(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, inner)) = rest.split_once("[[")
        && let Some((_, after)) = inner.split_once("]]")
    {
        out.push_str(before);
        out.push_str("[[]]");
        rest = after;
    }
    out + rest
}

// 64-bit FNV-1a of `seed`, which the web view can work out too. It only tells the comments
// of one thread apart; whoever deletes one is checked on its own.
fn derived_id(seed: &str) -> String {
    let hash = seed.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{DERIVED_ID}{hash:016x}")
}

// `> **writer:** text` as its writer and text.
fn speaker_line(line: &str) -> Option<(&str, &str)> {
    let (writer, text) = line.strip_prefix("> **")?.split_once(":** ")?;
    (!writer.is_empty() && !writer.contains('*')).then_some((writer, text))
}

fn add_entries(
    path: &str,
    text: &str,
    mode: ReviewMode,
    annotations: &[(&Annotation, Option<Place>)],
    says: &str,
) -> Result<(String, Vec<String>)> {
    if annotations.is_empty() {
        return Err(invalid(path, "a review needs at least one annotation"));
    }
    let envelope = Envelope::split(text);
    let mut body = envelope.body.to_owned();
    let mut used = used_ids(&body, envelope.review.unwrap_or_default());
    let mut entries = String::new();
    let mut ids = Vec::new();
    for &(annotation, place) in annotations {
        check_annotation(path, mode, annotation)?;
        let at = locate(path, &body, &annotation.quote, place)?;
        let next = next_id(&used);
        used.insert(next);
        let id = format!("c{next}");
        let end = at + annotation.quote.len();
        let marked = marked(&id, &annotation.quote);
        let marked_body = [&body[..at], &marked, &body[end..]].concat();
        // Tags between a link's brackets would show guests a hidden name. Checked as if the
        // mark came off again, which must leave the same links.
        let quote_start = at + marked.len() - MARK_CLOSE.len() - annotation.quote.len();
        let after = at + marked.len();
        let kept = [
            (0..at, 0),
            (quote_start..after - MARK_CLOSE.len(), at),
            (after..marked_body.len(), end),
        ]
        .map(|(from, to)| Kept { from, to });
        let frontmatter = envelope.frontmatter.unwrap_or_default();
        if !keeps_links(frontmatter, &marked_body, &body, &kept) {
            return Err(invalid(path, "a comment there would break a link"));
        }
        body = marked_body;
        entries.push_str(&entry_text(&id, annotation, says));
        ids.push(id);
    }
    let file = with_entries(envelope.frontmatter, body, envelope.review, &entries);
    Ok((file, ids))
}

// The file with `entries` added at the end of its review block, made when there is none.
fn with_entries(
    frontmatter: Option<&str>,
    mut body: String,
    review: Option<&str>,
    entries: &str,
) -> String {
    let block = match review {
        Some(review) => {
            let end = review.rfind(REVIEW_END).unwrap_or(review.len());
            let mut block = review[..end].to_owned();
            if !block.ends_with('\n') {
                block.push('\n');
            }
            block + entries + &review[end..]
        }
        None => {
            space_before_block(&mut body);
            format!("{REVIEW_START}\n{BLOCK_HEADING}\n{entries}{REVIEW_END}\n")
        }
    };
    [frontmatter.unwrap_or_default(), &body, &block].concat()
}

// Leaves a blank line between `body` and the review block to follow it.
fn space_before_block(body: &mut String) {
    if !body.is_empty() {
        if !body.ends_with('\n') {
            body.push('\n');
        }
        body.push('\n');
    }
}

// A file without its review block and the blank line before it.
pub fn note_text(text: &str) -> &str {
    let envelope = Envelope::split(text);
    let Some(review) = envelope.review else {
        return text;
    };
    let spacing = usize::from(envelope.body.ends_with("\n\n"));
    &text[..text.len() - review.len() - spacing]
}

// What a link guest's `pushed` file may change: the note alone, as the writer stores text,
// with every start marker left in it broken, so none can open a review block later. A block
// at its end goes only when `served`, the file it was edited from, had one to send back.
pub fn link_guest_text(pushed: &str, served: &str) -> String {
    let normalized = normalize_text(pushed.trim_start_matches('\u{feff}').as_bytes());
    let text = String::from_utf8_lossy(&normalized);
    break_start_markers(match Envelope::split(served).review {
        Some(_) => note_text(&text),
        None => &text,
    })
}

// The file with its review block last, when another program wrote note text below it, joined
// with the comments added at the end since. Anything but one whole block of comments outside
// code stays as it is.
pub fn block_last(text: &str) -> Cow<'_, str> {
    moved_block(text).map_or(Cow::Borrowed(text), Cow::Owned)
}

fn moved_block(text: &str) -> Option<String> {
    let envelope = Envelope::split(text);
    let body = envelope.body;
    let (before, rest) = body.split_once(REVIEW_START)?;
    let alone = before.is_empty() || before.ends_with('\n');
    if !alone || rest.contains(REVIEW_START) || ends_in_code(before) {
        return None;
    }
    let mut len = 0;
    let closed = body[before.len()..].split_inclusive('\n').any(|line| {
        len += line.len();
        line.trim_end() == REVIEW_END
    });
    let from = envelope.frontmatter.unwrap_or_default().len() + before.len();
    let block = &text[from..from + len];
    if !closed || comments_from(block).is_none() || entry_spans(block).is_empty() {
        return None;
    }
    let (first, last) = match envelope.review {
        None => (block, ""),
        Some(last) => joined(block, last)?,
    };
    let joined = [first, last].concat();
    // The blank line before the block goes with it, unless the text below would then join the
    // paragraph above and lose or gain a link.
    let without_blank = before
        .strip_suffix('\n')
        .filter(|cut| cut.ends_with('\n'))
        .map(|_| from - 1);
    let below = from + len..note_text(text).len();
    without_blank.into_iter().chain([from]).find_map(|above| {
        let file = with_block([&text[..above], &text[below.clone()]].concat(), &joined)?;
        let block_at = file.len() - joined.len();
        let kept = [
            (0..above, 0),
            (from..from + first.len(), block_at),
            (text.len() - last.len()..text.len(), block_at + first.len()),
            (below.clone(), above),
        ];
        // The parts can join into Markdown that hides a link from projection: a fence that ended
        // in the block starts one without it. A block on top keeps the lines below it from being
        // the frontmatter. Then the block stays where it is.
        let stays = stored_frontmatter(&file) == stored_frontmatter(text)
            && same_links(&link_starts(text), &link_starts(&file), &kept);
        stays.then_some(file)
    })
}

// Where a written block's comments start, below its heading.
fn comments_from(block: &str) -> Option<usize> {
    let mut lines = block.split_inclusive('\n');
    let (start, heading) = (lines.next()?, lines.next()?);
    let written = start.trim_end() == REVIEW_START && heading.trim_end() == BLOCK_HEADING;
    written.then_some(start.len() + heading.len())
}

// The parts of `block` and of the `last` block that make one, when no comment id is in both.
fn joined<'a>(block: &'a str, last: &'a str) -> Option<(&'a str, &'a str)> {
    let first = &block[..block.rfind(REVIEW_END)?];
    let last = &last[comments_from(last)?..];
    let ids = |part: &str| review_entries(part).into_iter().map(|entry| entry.id);
    let of_both: Vec<String> = ids(first).chain(ids(last)).collect();
    let unique = of_both.iter().collect::<HashSet<_>>().len() == of_both.len();
    let whole = ids(&[first, last].concat()).eq(of_both.iter().cloned());
    (unique && whole).then_some((first, last))
}

// Whether the links that start at `before` in the `kept` parts of a text are those at `after`
// once each part is where it is told to go.
fn same_links(before: &[usize], after: &[usize], kept: &[(Range<usize>, usize)]) -> bool {
    kept.iter().all(|(from, to)| {
        let within = |starts: &[usize], range: Range<usize>| -> Vec<usize> {
            let first = starts.partition_point(|start| *start < range.start);
            let links = starts[first..].iter().take_while(|at| **at < range.end);
            links.map(|at| at - range.start).collect()
        };
        within(before, from.clone()) == within(after, *to..to + from.len())
    })
}

// `note` with `block` after it as its review block. `None` when the file would not read back
// with that block, as when an unclosed frontmatter fence takes it in.
pub(crate) fn with_block(note: String, block: &str) -> Option<String> {
    let mut file = note;
    if Envelope::split(&file).body.is_empty() {
        if !file.is_empty() && !file.ends_with('\n') {
            file.push('\n');
        }
    } else {
        space_before_block(&mut file);
    }
    file.push_str(block);
    (Envelope::split(&file).review == Some(block)).then_some(file)
}

// `note` followed by the review block of `stored`, byte for byte; `None` as `with_block`. The
// note `stored` has already leaves the lines before its block as they are.
pub fn with_review_of(note: &str, stored: &str) -> Option<String> {
    if note == note_text(stored) {
        return Some(stored.to_owned());
    }
    // Merging or mapping links back can bring a marker in again.
    let note = break_start_markers(note);
    match Envelope::split(stored).review {
        Some(review) => with_block(note, review),
        None => Some(note),
    }
}

fn break_start_markers(text: &str) -> String {
    text.replace(REVIEW_START, BROKEN_START)
}

// Accept Change: the passage marked `id` becomes the suggested text, and the entry goes.
pub fn accept_suggestion(path: &str, text: &str, id: &str) -> Result<String> {
    let envelope = Envelope::split(text);
    let review = envelope.review.unwrap_or_default();
    let span = find_entry(path, review, id)?;
    let suggestion = parse_entry(&review[span.range.clone()])
        .suggestion
        .ok_or_else(|| VaultError::NotFound(format!("a suggested change for {id} in {path}")))?;
    let (body, marked) = replace_marks(path, &envelope, id, Some(&suggestion.new))?;
    if !marked {
        return Err(VaultError::NotFound(format!(
            "the passage {id} marks in {path}"
        )));
    }
    Ok(assemble(
        envelope.frontmatter,
        body,
        &without_entry(review, span.range),
    ))
}

// `text` once every comment on it is settled, by dismissing them and, when one suggests a
// change, by accepting those; nothing when no passage is marked.
pub(crate) fn settled(text: &str) -> Vec<String> {
    let envelope = Envelope::split(text);
    let marks = marks(envelope.body);
    if marks.is_empty() {
        return Vec::new();
    }
    let suggested: HashMap<String, String> = review_entries(envelope.review.unwrap_or_default())
        .into_iter()
        .filter_map(|entry| Some((entry.id, entry.suggestion?.new)))
        .collect();
    let settle = |accept: bool| {
        let replacement = |mark: &Mark| {
            let new = suggested.get(&mark.id).filter(|_| accept);
            new.map(String::as_str)
        };
        let body = without_marks(&envelope, &marks, replacement)
            .unwrap_or_else(|| unmarked(envelope.body, &marks, replacement, Gap::Nothing).0);
        [envelope.frontmatter.unwrap_or_default(), &body].concat()
    };
    let mut texts = vec![settle(false)];
    if marks.iter().any(|mark| suggested.contains_key(&mark.id)) {
        texts.push(settle(true));
    }
    texts
}

// Dismiss: the passage marked `id` stays as plain text, and the entry goes. Either may be
// missing already (a human deleted the passage, or edited the block).
pub fn dismiss_comment(path: &str, text: &str, id: &str) -> Result<String> {
    let envelope = Envelope::split(text);
    let review = envelope.review.unwrap_or_default();
    let (body, marked) = replace_marks(path, &envelope, id, None)?;
    let review = match find_entry(path, review, id) {
        Ok(span) => without_entry(review, span.range),
        Err(error) if !marked => return Err(error),
        Err(_) => review.to_owned(),
    };
    Ok(assemble(envelope.frontmatter, body, &review))
}

// Reply: `> **User:** <reply>` at the end of entry `id`, for the agent's next pass.
pub fn reply_to_comment(path: &str, text: &str, id: &str, reply: &str) -> Result<String> {
    append_reply(path, text, id, &says(path, USER)?, reply)
}

fn append_reply(path: &str, text: &str, id: &str, says: &str, reply: &str) -> Result<String> {
    if reply.trim().is_empty() {
        return Err(invalid(path, "a reply needs some text"));
    }
    if has_block_marker(reply) {
        return Err(invalid(
            path,
            "review text can't hold the review block's markers",
        ));
    }
    let envelope = Envelope::split(text);
    let review = envelope.review.unwrap_or_default();
    let span = find_entry(path, review, id)?;
    let at = span.range.start + review[span.range].trim_end().len();
    let mut lines = String::new();
    push_quoted(&mut lines, says, reply);
    let review = [
        &review[..at],
        "\n",
        lines.trim_end_matches('\n'),
        &review[at..],
    ]
    .concat();
    Ok([
        envelope.frontmatter.unwrap_or_default(),
        envelope.body,
        &review,
    ]
    .concat())
}

fn check_annotation(path: &str, mode: ReviewMode, annotation: &Annotation) -> Result<()> {
    let refuse = |reason| Err(invalid(path, reason));
    if annotation.quote.trim().is_empty() {
        return refuse("each annotation needs a quote");
    }
    if annotation.quote.contains(['\n', '\r']) {
        return refuse("a quote must sit on one line; quote part of the passage");
    }
    if annotation.comment.trim().is_empty() {
        return refuse("each annotation needs a comment");
    }
    match (&annotation.suggestion, mode) {
        (Some(_), ReviewMode::CommentOnly) => {
            return refuse(
                "a comment_only review can't suggest changes; leave out suggestion or use mode suggest",
            );
        }
        (Some(suggestion), ReviewMode::Suggest) if suggestion.contains(['\n', '\r']) => {
            return refuse(
                "a suggestion replaces a passage on one line, so it can't hold a line break",
            );
        }
        _ => {}
    }
    let texts = [
        Some(&annotation.quote),
        Some(&annotation.comment),
        annotation.suggestion.as_ref(),
    ];
    if texts
        .into_iter()
        .flatten()
        .any(|text| has_block_marker(text))
        // A line break in the quote is a space in its title, which can complete a marker.
        || has_block_marker(&title(&annotation.quote))
    {
        return refuse("review text can't hold the review block's markers");
    }
    Ok(())
}

// Whether a comment's line would read as the start of another writer's comment.
fn poses_as_writer(line: &str) -> bool {
    line.starts_with("**") && line.contains(":**")
}

// A line written as `\<line> `, as typed. No other written line ends in a space, so one typed
// with a backslash stays as it is. The web view does the same (src/webview/noteText.js).
fn unescaped(line: &str) -> &str {
    line.strip_prefix('\\')
        .and_then(|line| line.strip_suffix(' '))
        .filter(|line| poses_as_writer(line) && !line.ends_with(' '))
        .unwrap_or(line)
}

// Every character some editor or tool breaks a line at.
fn is_line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

fn has_block_marker(text: &str) -> bool {
    text.contains(REVIEW_START) || text.contains(REVIEW_END)
}

fn invalid(path: &str, reason: &'static str) -> VaultError {
    VaultError::PathInvalid {
        path: path.to_owned(),
        reason,
    }
}

fn marked(id: &str, passage: &str) -> String {
    format!("{MARK_OPEN}{id}{MARK_ID_END}{passage}{MARK_CLOSE}")
}

// Where the one place `quote` matches in `body` starts, or the chosen `place` of it: outside existing marks, fenced code
// and code spans, and not from or to inside a link's target, which a tag there would change.
// Overlapping matches count, so `aa` in `aaa` is ambiguous.
fn locate(path: &str, body: &str, quote: &str, place: Option<Place>) -> Result<usize> {
    let marks = marks(body);
    let targets: Vec<Range<usize>> = wikilink_inners(body)
        .into_iter()
        .map(|(inner, _)| {
            let end = body[inner.clone()].find('|').unwrap_or(inner.len());
            inner.start..inner.start + end + 1
        })
        .collect();
    let mut found = Vec::new();
    for (offset, line) in code_free_lines(body) {
        let code = inline_code_ranges(line);
        for start in starts(line, quote) {
            let end = start + quote.len();
            let in_code = overlaps(&code, |span| span, start..end);
            let (start_in_body, end_in_body) = (offset + start, offset + end);
            let marked = overlaps(&marks, |mark| &mark.span, start_in_body..end_in_body);
            let cuts = |at: usize| overlaps(&targets, |target| target, at..at + 1);
            if !in_code && !marked && !cuts(start_in_body) && !cuts(end_in_body) {
                found.push(start_in_body);
            }
        }
    }
    let (at, matches) = match (place, found.as_slice()) {
        (Some(place), found) => (chosen(body, quote, found, place), 0),
        (None, [at]) => (Some(*at), 1),
        (None, found) => (None, found.len()),
    };
    at.ok_or_else(|| VaultError::AmbiguousQuote {
        path: path.to_owned(),
        quote: quote.to_owned(),
        matches,
    })
}

// Which of the places `found` for `quote`, in order, the page shows as `place`. None for one in
// a link or code, or when the page changed since it was counted.
fn chosen(body: &str, quote: &str, found: &[usize], place: Place) -> Option<usize> {
    let (text, _) = md_codec::parse(body).selectable_text("");
    let mut shown = starts(&text, quote);
    let wanted = shown.nth(place.nth)?;
    if place.nth + 1 + shown.count() != place.of {
        return None;
    }
    // Where a mark put at `at` shows.
    let id = format!("c{}", next_id(&used_ids(body, "")));
    let shows = |at: usize| {
        let marks = [&body[..at], &marked(&id, quote), &body[at + quote.len()..]].concat();
        let (with_mark, range) = md_codec::parse(&marks).selectable_text(&id);
        range.filter(|range| with_mark == text && text[range.clone()] == *quote)
    };
    let is_wanted = |at: &usize| shows(*at).is_some_and(|range| range.start == wanted);
    // Mostly every place shown is one found.
    let first = found.get(place.nth).filter(|_| found.len() == place.of);
    if let Some(at) = first.filter(|at| is_wanted(at)) {
        return Some(*at);
    }
    let (mut low, mut high, mut tries) = (0, found.len(), 0);
    while low < high && tries < MAX_PLACE_TRIES {
        let middle = (low + high) / 2;
        // One in an address or the like shows nowhere, so the next that shows is looked at.
        let mut seen = middle;
        let at = loop {
            tries += 1;
            match shows(found[seen]) {
                Some(range) => break Some(range.start),
                None if seen + 1 < high && tries < MAX_PLACE_TRIES => seen += 1,
                None => break None,
            }
        };
        match at.map(|at| at.cmp(&wanted)) {
            Some(Ordering::Equal) => return Some(found[seen]),
            Some(Ordering::Less) => low = seen + 1,
            Some(Ordering::Greater) | None => high = middle,
        }
    }
    None
}

// Where `quote` starts in `text`, each time it does.
fn starts<'t>(text: &'t str, quote: &'t str) -> impl Iterator<Item = usize> {
    let mut from = 0;
    std::iter::from_fn(move || {
        let at = from + text[from..].find(quote)?;
        from = at + text[at..].chars().next().map_or(1, char::len_utf8);
        Some(at)
    })
}

// Whether `range` meets one of `items`, whose spans are in order and apart.
fn overlaps<T>(items: &[T], span: impl Fn(&T) -> &Range<usize>, range: Range<usize>) -> bool {
    let next = items.partition_point(|item| span(item).end <= range.start);
    items
        .get(next)
        .is_some_and(|item| span(item).start < range.end)
}

fn marks(body: &str) -> Vec<Mark> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = body[from..].find(MARK_OPEN) {
        let start = from + at;
        let id_start = start + MARK_OPEN.len();
        // Only the digits are read, so tags left open don't scan the rest each time.
        let rest = &body[id_start..];
        let digits = rest.bytes().skip(1).take_while(u8::is_ascii_digit).count();
        let id = rest
            .get(..1 + digits)
            .filter(|id| is_comment_id(id) && rest[id.len()..].starts_with(MARK_ID_END));
        let Some(id) = id else {
            from = id_start;
            continue;
        };
        let inner_start = id_start + id.len() + MARK_ID_END.len();
        let Some(close) = body[inner_start..].find(MARK_CLOSE) else {
            break;
        };
        let inner = inner_start..inner_start + close;
        let end = inner.end + MARK_CLOSE.len();
        found.push(Mark {
            id: id.to_owned(),
            span: start..end,
            inner,
        });
        from = end;
    }
    found
}

// `line` as it reads once its comment marks are gone; `None` when text around their tags
// would join into another tag.
pub(crate) fn without_mark_tags(line: &str) -> Option<String> {
    let mut parts = line.split(MARK_OPEN);
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        match part.split_once(MARK_ID_END) {
            Some((id, rest)) if is_comment_id(id) => out.push_str(rest),
            _ => return None,
        }
    }
    let out = out.replace(MARK_CLOSE, "");
    (!out.contains(MARK_OPEN) && !out.contains(MARK_CLOSE)).then_some(out)
}

// A snippet without its comment marks' tags; only an end marked `…` was cut, maybe in one.
pub(crate) fn snippet_without_marks(snippet: &str) -> String {
    let (lead, text) = match snippet.strip_prefix('…') {
        Some(text) => ("…", text),
        None => ("", snippet),
    };
    let (text, trail) = match text.strip_suffix('…') {
        Some(text) => (text, "…"),
        None => (text, ""),
    };
    let text = match text.find('>').map(|at| text.split_at(at + 1)) {
        Some((tag, rest)) if !lead.is_empty() && ends_mark_tag(tag) => rest,
        _ => text,
    };
    let mut rest = match text.rfind('<').map(|at| text.split_at(at)) {
        Some((kept, tag)) if !trail.is_empty() && starts_mark_tag(tag) => kept,
        _ => text,
    };
    let mut out = lead.to_owned();
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = after_mark_tag(&rest[at..]).unwrap_or_else(|| {
            out.push('<');
            &rest[at + 1..]
        });
    }
    out + rest + trail
}

fn after_mark_tag(text: &str) -> Option<&str> {
    if let Some(after) = text.strip_prefix(MARK_CLOSE) {
        return Some(after);
    }
    let (id, after) = text.strip_prefix(MARK_OPEN)?.split_once(MARK_ID_END)?;
    is_comment_id(id).then_some(after)
}

// Whether `text` is the last part of a mark's tag, as `c1">`.
fn ends_mark_tag(text: &str) -> bool {
    MARK_CLOSE.ends_with(text)
        || MARK_ID_END.ends_with(text)
        || text.strip_suffix(MARK_ID_END).is_some_and(|open| {
            let before = open.trim_end_matches(|c: char| c.is_ascii_digit());
            let named = before
                .strip_suffix('c')
                .is_some_and(|tag| MARK_OPEN.ends_with(tag));
            before.len() < open.len() && (before.is_empty() || named)
        })
}

// Whether `text` is the first part of a mark's tag, as `<mark data`.
fn starts_mark_tag(text: &str) -> bool {
    MARK_CLOSE.starts_with(text)
        || MARK_OPEN.starts_with(text)
        || text.strip_prefix(MARK_OPEN).is_some_and(|id| {
            let id = id.strip_suffix('"').unwrap_or(id);
            id == "c" || is_comment_id(id)
        })
}

// The envelope's body with each mark of `id` replaced by `replacement`, or by its passage when
// `None`, and whether it had one. Text on both sides of a tag can join into Markdown that
// hides a link from projection, such as a code fence above it, so that stays apart. A new text
// that would do it is escaped, or goes next to the passage.
fn replace_marks(
    path: &str,
    envelope: &Envelope,
    id: &str,
    replacement: Option<&str>,
) -> Result<(String, bool)> {
    let body = envelope.body;
    let marks: Vec<Mark> = marks(body)
        .into_iter()
        .filter(|mark| mark.id == id)
        .collect();
    let escaped = replacement.map(escaped).unwrap_or_default();
    // Next to the passage, whose half of a code block has to stay.
    let beside = |mark: &Mark| format!("{escaped}{UNSEEN_SPACE}{}", &body[mark.inner.clone()]);
    let beside: HashMap<usize, String> = marks
        .iter()
        .map(|mark| (mark.inner.start, beside(mark)))
        .collect();
    let hides = |replaced: &String| !exposes_more(replaced, &[body, replacement.unwrap_or("")]);
    let replaced = without_marks(envelope, &marks, |_| replacement)
        .or_else(|| without_marks(envelope, &marks, |_| Some(&escaped)).filter(hides))
        .or_else(|| {
            let beside = |mark: &Mark| beside.get(&mark.inner.start).map(String::as_str);
            without_marks(envelope, &marks, beside).filter(hides)
        });
    let Some(mut replaced) = replaced else {
        return Err(invalid(
            path,
            "this would turn links on the page into code, or code into links",
        ));
    };
    // The same joining can make a start marker, opening a forged block.
    let markers = |text: &str| text.matches(REVIEW_START).count();
    if markers(&replaced) > markers(body) {
        replaced = break_start_markers(&replaced);
    }
    Ok((replaced, !marks.is_empty()))
}

// The body of `envelope` with `marks` replaced, put together so that the links in the rest of it
// stay what they are; `None` when no way does that.
fn without_marks<'t>(
    envelope: &Envelope<'t>,
    marks: &[Mark],
    replacement: impl Fn(&Mark) -> Option<&'t str>,
) -> Option<String> {
    let frontmatter = envelope.frontmatter.unwrap_or_default();
    let before = envelope.assemble();
    [Gap::Nothing, Gap::Joins, Gap::Unseen]
        .into_iter()
        .map(|gap| unmarked(envelope.body, marks, &replacement, gap))
        .find(|(replaced, kept)| {
            // The body's first lines can become frontmatter too, closed as late as the block.
            let text = [frontmatter, replaced, envelope.review.unwrap_or_default()].concat();
            stored_frontmatter(&text) == stored_frontmatter(&before)
                && keeps_links(frontmatter, envelope.body, replaced, kept)
        })
        .map(|(replaced, _)| replaced)
}

// `text` with its marks for code and tags read as text wherever it stands. Its links stay ones,
// as their names would show as text.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            // An escaped one still closes code.
            '`' => out.push_str("&#96;"),
            '\\' | '~' | '<' | '>' => out.extend(['\\', c]),
            _ => out.push(c),
        }
    }
    out
}

// A stretch of a body that stays as it is, and where it starts afterwards.
struct Kept {
    from: Range<usize>,
    to: usize,
}

// What goes where a mark's tag was.
#[derive(Clone, Copy, PartialEq)]
enum Gap {
    Nothing,
    // A character where the text around it would join into other Markdown.
    Joins,
    // An unseen space, which leaves the Markdown around it as the tag did.
    Unseen,
}

// `body` with `marks` replaced, and what it kept.
fn unmarked<'t>(
    body: &'t str,
    marks: &[Mark],
    replacement: impl Fn(&Mark) -> Option<&'t str>,
    gap: Gap,
) -> (String, Vec<Kept>) {
    // Each part, with where one that stays starts.
    let mut parts = Vec::with_capacity(2 * marks.len() + 1);
    let mut last = 0;
    for mark in marks {
        parts.push((&body[last..mark.span.start], Some(last)));
        parts.push(match replacement(mark) {
            Some(text) => (text, None),
            None => (&body[mark.inner.clone()], Some(mark.inner.start)),
        });
        last = mark.span.end;
    }
    parts.push((&body[last..], Some(last)));
    let fences = match gap {
        Gap::Joins => fence_joins(&parts),
        _ => HashSet::new(),
    };
    let mut out = String::with_capacity(body.len());
    let mut kept = Vec::new();
    for (index, (text, from)) in parts.into_iter().enumerate() {
        // No tag comes before the first part.
        let between = match gap {
            Gap::Joins if fences.contains(&index) => Some('\\'),
            // The text around it would join into a link or an escaped one.
            Gap::Joins if out.ends_with(['[', '\\']) && text.starts_with('[') => Some(' '),
            Gap::Unseen if index > 0 && !out.ends_with(UNSEEN_SPACE) => Some(UNSEEN_SPACE),
            _ => None,
        };
        out.extend(between);
        if let Some(start) = from {
            kept.push(Kept {
                from: start..start + text.len(),
                to: out.len(),
            });
        }
        out.push_str(text);
    }
    (out, kept)
}

// The parts, by index, that would join the text before them into a code fence. Each line is
// read once, however many parts it has.
fn fence_joins(parts: &[(&str, Option<usize>)]) -> HashSet<usize> {
    let mut end = 0;
    let mut joins = parts
        .iter()
        .enumerate()
        .map(|(index, (text, _))| {
            end += text.len();
            (index, end - text.len())
        })
        .skip(1)
        .peekable();
    let text: String = parts.iter().map(|(text, _)| *text).collect();
    let mut found = HashSet::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let end = offset + line.len();
        let joined: Vec<(usize, usize)> =
            std::iter::from_fn(|| joins.next_if(|(_, start)| *start < end)).collect();
        if !joined.is_empty()
            && let Some(at) = fence_start(line)
        {
            let opened = offset + at + MIN_FENCE;
            let last = joined.iter().rfind(|(_, start)| *start < opened);
            found.extend(last.map(|(index, _)| *index));
        }
        offset = end;
    }
    found
}

// Whether the links outside code in the kept parts of `body` are those of `replaced`: one that
// went into code would show guests its page's name, and one that came out of it could open a
// file that was hidden from them.
fn keeps_links(frontmatter: &str, body: &str, replaced: &str, kept: &[Kept]) -> bool {
    let starts = |body: &str| -> Vec<usize> {
        note_line_links(frontmatter, body)
            .into_iter()
            .filter(|link| !link.in_code)
            .filter_map(|link| link.inner.start.checked_sub(frontmatter.len()))
            .collect()
    };
    let (before, after) = (starts(body), starts(replaced));
    let has = |starts: &[usize], start: usize| starts.binary_search(&start).is_ok();
    // With one more `[` before it, a link starts there and stays hidden.
    let stay = before.iter().all(|start| {
        let part = kept.partition_point(|part| part.from.end <= *start);
        let Some(part) = kept.get(part).filter(|part| part.from.contains(start)) else {
            return true;
        };
        let now = part.to + start - part.from.start;
        has(&after, now) || now > 0 && has(&after, now - 1)
    });
    stay && after.iter().all(|now| {
        let part = kept.partition_point(|part| part.to + part.from.len() <= *now);
        let Some(part) = kept.get(part).filter(|part| part.to <= *now) else {
            return true;
        };
        let start = part.from.start + now - part.to;
        has(&before, start) || has(&before, start + 1)
    })
}

// `c` and digits, as `c12`.
fn is_comment_id(id: &str) -> bool {
    id.strip_prefix('c')
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

fn id_number(id: &str) -> Option<u32> {
    id.strip_prefix('c')?.parse().ok()
}

// The id numbers the body's marks and the block's entries use.
fn used_ids(body: &str, review: &str) -> HashSet<u32> {
    let in_body = marks(body)
        .into_iter()
        .filter_map(|mark| id_number(&mark.id));
    let in_review = entry_spans(review)
        .into_iter()
        .filter_map(|span| id_number(&span.id));
    in_body.chain(in_review).collect()
}

// One past the highest used id, or the lowest free one when a mark typed by hand holds the
// top number, so no two threads ever share an id.
fn next_id(used: &HashSet<u32>) -> u32 {
    let past = used
        .iter()
        .max()
        .map_or(Some(1), |high| high.checked_add(1));
    past.or_else(|| (1..u32::MAX).find(|id| !used.contains(id)))
        .unwrap_or(u32::MAX)
}

fn entry_text(id: &str, annotation: &Annotation, says: &str) -> String {
    let mode = match annotation.suggestion {
        Some(_) => ReviewMode::Suggest,
        None => ReviewMode::CommentOnly,
    };
    let mut text = heading(id, &title(&annotation.quote), mode);
    push_quoted(&mut text, says, &annotation.comment);
    if let Some(suggestion) = &annotation.suggestion {
        let added = if suggestion.is_empty() {
            "+".to_owned()
        } else {
            format!("+ {suggestion}")
        };
        text.push_str(&format!(
            "{DIFF_OPEN}\n- {}\n{added}\n{DIFF_CLOSE}\n",
            annotation.quote
        ));
    }
    text
}

// An entry's `### [cN] title (`mode: …` · `status: open`)` line, after a blank line.
fn heading(id: &str, title: &str, mode: ReviewMode) -> String {
    format!(
        "\n{ENTRY_OPEN}{id}] {title}{MODE_OPEN}{}` · `status: open`)\n",
        mode.as_str()
    )
}

// The quote in curly quotes, cut to TITLE_CHARS characters or after the link they end in,
// as part of a link isn't one.
fn title(quote: &str) -> String {
    let quote = quote.trim();
    let end = quote
        .char_indices()
        .nth(TITLE_CHARS)
        .map_or(quote.len(), |(at, _)| at);
    let end = line_links(quote)
        .into_iter()
        .find(|link| (link.whole.start + 1..link.whole.end).contains(&end))
        .map_or(end, |link| link.whole.end);
    let title = quote[..end].replace(is_line_break, " ");
    let more = if end < quote.len() { CUT } else { "" };
    format!("“{title}{more}”")
}

// The links of a review block, those in inline code too, placed in `review`:
// - Each line is read on its own, as a suggested change shows in a code fence.
// - A title is read without what follows it, whose backticks could pair with its own.
// - Earlier versions cut titles inside links, so one left open there counts.
pub(crate) fn review_links(review: &str) -> Vec<LineLink> {
    let mut links = Vec::new();
    let mut offset = 0;
    for line in review.split_inclusive('\n') {
        match parse_heading(line) {
            Some((id, title, _)) => {
                let opened = ENTRY_OPEN.len() + id.len() + 1;
                let start = line.len() - line[opened..].trim_start().len();
                let end = start + title.len();
                let titled = every_line_link(title).into_iter().chain(cut_link(title));
                links.extend(titled.map(|link| link.at(offset + start)));
                let after = every_line_link(&line[end..]).into_iter();
                links.extend(after.map(|link| link.at(offset + end)));
            }
            None => links.extend(
                every_line_link(line)
                    .into_iter()
                    .map(|link| link.at(offset)),
            ),
        }
        offset += line.len();
    }
    links
}

// The link a cut title ends in.
fn cut_link(title: &str) -> Option<LineLink> {
    let text = title.strip_suffix('”')?.strip_suffix(CUT)?;
    let closed = text.rfind("]]").map_or(0, |at| at + 2);
    let open = closed + text[closed..].find("[[")?;
    let before = text[..open].chars().last();
    if before == Some('\\') {
        return None;
    }
    let embedded = before == Some('!');
    Some(LineLink {
        inner: open + 2..text.len(),
        whole: open - usize::from(embedded)..text.len(),
        embedded,
        in_code: false,
    })
}

// `text` as quoted lines, the first after `says`. A later line that would read as another
// writer's comment is written as `\<line> `, which `unescaped` takes off again.
fn push_quoted(out: &mut String, says: &str, text: &str) {
    let text = text.trim().replace("\r\n", "\n");
    for (index, line) in text.split(is_line_break).enumerate() {
        let line = line.trim_end();
        match index {
            0 => out.push_str(&format!("{says}{line}\n")),
            _ if line.is_empty() => out.push_str(">\n"),
            _ if poses_as_writer(line) => out.push_str(&format!("> \\{line} \n")),
            _ => out.push_str(&format!("> {line}\n")),
        }
    }
}

fn entry_spans(review: &str) -> Vec<EntrySpan> {
    let end = review.rfind(REVIEW_END).unwrap_or(review.len());
    let mut spans: Vec<EntrySpan> = Vec::new();
    let mut offset = 0;
    for line in review[..end].split_inclusive('\n') {
        if let Some((id, _, _)) = parse_heading(line.trim_end()) {
            if let Some(last) = spans.last_mut() {
                last.range.end = offset;
            }
            spans.push(EntrySpan {
                id: id.to_owned(),
                range: offset..end,
            });
        }
        offset += line.len();
    }
    spans
}

fn find_entry(path: &str, review: &str, id: &str) -> Result<EntrySpan> {
    entry_spans(review)
        .into_iter()
        .find(|span| span.id == id)
        .ok_or_else(|| VaultError::NotFound(format!("review comment {id} in {path}")))
}

// `### [c1] “title” (`mode: suggest` · `status: open`)` as its id, title and mode.
fn parse_heading(line: &str) -> Option<(&str, &str, ReviewMode)> {
    let (id, rest) = line.strip_prefix(ENTRY_OPEN)?.split_once(']')?;
    if !is_comment_id(id) {
        return None;
    }
    let rest = rest.trim();
    let (title, mode) = match rest.rfind(MODE_OPEN) {
        Some(at) => (&rest[..at], &rest[at + MODE_OPEN.len()..]),
        None => (rest, ""),
    };
    let mode = if mode.starts_with(ReviewMode::Suggest.as_str()) {
        ReviewMode::Suggest
    } else {
        ReviewMode::CommentOnly
    };
    Some((id, title.trim(), mode))
}

fn parse_entry(text: &str) -> ReviewEntry {
    let mut lines = text.lines();
    let (id, title, mode) =
        lines
            .next()
            .and_then(parse_heading)
            .unwrap_or(("", "", ReviewMode::CommentOnly));
    let mut entry = ReviewEntry {
        id: id.to_owned(),
        title: title.to_owned(),
        mode,
        comment: String::new(),
        suggestion: None,
        replies: Vec::new(),
    };
    let (mut old, mut new) = (None, None);
    let mut in_diff = false;
    for line in lines {
        if !in_diff {
            in_diff = line.trim_end() == DIFF_OPEN;
        } else if line.trim_end() == DIFF_CLOSE {
            in_diff = false;
        } else if let Some(text) = diff_text(line, '-') {
            old.get_or_insert(text);
        } else if let Some(text) = diff_text(line, '+') {
            new.get_or_insert(text);
        }
    }
    for ThreadComment { writer, text, .. } in thread_comments(text).into_iter().map(|s| s.comment) {
        match writer.as_str() {
            AGENT => entry.comment = text,
            USER => entry.replies.push(text),
            _ => {}
        }
    }
    entry.suggestion = new.map(|new: &str| Suggestion {
        old: old.unwrap_or_default().to_owned(),
        new: new.to_owned(),
    });
    entry
}

// A diff line's text after its `-` or `+`, and the space after that.
fn diff_text(line: &str, sign: char) -> Option<&str> {
    let rest = line.strip_prefix(sign)?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

// `review` without the entry at `range`. When no entry follows, the blank line before it goes
// too, so the end marker sits right under the last entry.
fn without_entry(review: &str, range: Range<usize>) -> String {
    let mut start = range.start;
    if review[range.end..].starts_with(REVIEW_END) && review[..start].ends_with("\n\n") {
        start -= 1;
    }
    [&review[..start], &review[range.end..]].concat()
}

// The file from its parts; a block left with no entry is stripped with the blank line before
// it (docs/01 §4, Auto-Cleanup).
fn assemble(frontmatter: Option<&str>, mut body: String, review: &str) -> String {
    let review = if !review.is_empty() && entry_spans(review).is_empty() {
        if body.ends_with("\n\n") {
            body.pop();
        }
        ""
    } else {
        review
    };
    [frontmatter.unwrap_or_default(), &body, review].concat()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::error::ErrorCode;

    const FRONT: &str = "---\ntitle: Essay\nwrite_policy: review_only\n---\n";

    fn note(body: &str) -> String {
        format!("{FRONT}{body}")
    }

    fn comment(quote: &str, comment: &str) -> Annotation {
        Annotation {
            quote: quote.to_owned(),
            comment: comment.to_owned(),
            suggestion: None,
        }
    }

    fn suggest(quote: &str, comment: &str, suggestion: &str) -> Annotation {
        Annotation {
            suggestion: Some(suggestion.to_owned()),
            ..self::comment(quote, comment)
        }
    }

    fn review(text: &str, mode: ReviewMode, annotations: &[Annotation]) -> String {
        add_review("essay.md", text, mode, annotations).unwrap().0
    }

    fn entries(text: &str) -> Vec<ReviewEntry> {
        review_entries(Envelope::split(text).review.unwrap_or_default())
    }

    #[test]
    fn threads_list_each_comment_with_its_writer_in_file_order() {
        let text = note("One passage and another.\n");
        let (text, first) =
            start_thread("essay.md", &text, ("One", None), "alice", "Why?").unwrap();
        let text = reply_as(
            "essay.md",
            &text,
            &first,
            "Bob (guest via link)",
            "Because.\nSee.",
        )
        .unwrap();
        let (text, _) = start_thread("essay.md", &text, ("another", None), "bob", "Typo.").unwrap();
        let threads = review_threads(Envelope::split(&text).review.unwrap());
        let said: Vec<Vec<(&str, &str)>> = threads
            .iter()
            .map(|thread| {
                let comments = thread.comments.iter();
                comments
                    .map(|c| (c.writer.as_str(), c.text.as_str()))
                    .collect()
            })
            .collect();
        assert_eq!(
            said,
            [
                vec![
                    ("alice", "Why?"),
                    ("Bob (guest via link)", "Because.\nSee.")
                ],
                vec![("bob", "Typo.")],
            ]
        );
        assert_eq!(threads[0].title, "“One”");
    }

    #[test]
    fn marks_the_quote_and_appends_the_block_as_docs_01_shows_it() {
        let text = note("Linearizable under asynchronous network partitions without clocks.\n");
        let (reviewed, ids) = add_review(
            "essay.md",
            &text,
            ReviewMode::Suggest,
            &[suggest(
                "asynchronous network partitions",
                "FLP rules this out.\nAssume partial synchrony.",
                "partially synchronous networks",
            )],
        )
        .unwrap();
        assert_eq!(ids, ["c1"]);
        let expected = note(
            "Linearizable under <mark data-c=\"c1\">asynchronous network partitions</mark> without clocks.\n\
             \n\
             <!-- cortex-review:start -->\n\
             ## Agent Review\n\
             \n\
             ### [c1] “asynchronous network partitions” (`mode: suggest` · `status: open`)\n\
             > **Agent:** FLP rules this out.\n\
             > Assume partial synchrony.\n\
             ```diff\n\
             - asynchronous network partitions\n\
             + partially synchronous networks\n\
             ```\n\
             <!-- cortex-review:end -->\n",
        );
        assert_eq!(reviewed, expected);
    }

    #[test]
    fn reads_back_the_docs_01_example() {
        let text = "Body <mark data-c=\"c1\">x</mark>\n\n<!-- cortex-review:start -->\n## Agent Review\n\n### [c1] Technical Accuracy (`mode: suggest` · `status: open`)\n> **Agent:** FLP impossibility; clarify GST.\n```diff\n- asynchronous network partitions\n+ partially synchronous networks after Global Stabilization Time (GST)\n```\n<!-- cortex-review:end -->\n";
        assert_eq!(
            entries(text),
            [ReviewEntry {
                id: "c1".to_owned(),
                title: "Technical Accuracy".to_owned(),
                mode: ReviewMode::Suggest,
                comment: "FLP impossibility; clarify GST.".to_owned(),
                suggestion: Some(Suggestion {
                    old: "asynchronous network partitions".to_owned(),
                    new: "partially synchronous networks after Global Stabilization Time (GST)"
                        .to_owned(),
                }),
                replies: Vec::new(),
            }],
        );
    }

    #[test]
    fn a_second_pass_numbers_past_existing_ids_and_extends_the_block() {
        let first = review(
            &note("One alpha. Two beta.\n"),
            ReviewMode::CommentOnly,
            &[comment("alpha", "First.")],
        );
        let (second, ids) = add_review(
            "essay.md",
            &first,
            ReviewMode::CommentOnly,
            &[comment("beta", "Second."), comment("Two", "Third.")],
        )
        .unwrap();
        assert_eq!(ids, ["c2", "c3"]);
        assert!(second.contains(
            "One <mark data-c=\"c1\">alpha</mark>. <mark data-c=\"c3\">Two</mark> <mark data-c=\"c2\">beta</mark>.\n"
        ));
        let found: Vec<_> = entries(&second).into_iter().map(|e| e.id).collect();
        assert_eq!(found, ["c1", "c2", "c3"]);
        assert_eq!(second.matches(REVIEW_START).count(), 1);
        assert!(second.ends_with("> **Agent:** Third.\n<!-- cortex-review:end -->\n"));
    }

    #[test]
    fn ids_continue_past_a_mark_whose_entry_is_gone() {
        let text = note("Kept <mark data-c=\"c7\">old</mark> mark, and new text.\n");
        let (_, ids) = add_review(
            "essay.md",
            &text,
            ReviewMode::CommentOnly,
            &[comment("new text", "Hm.")],
        )
        .unwrap();
        assert_eq!(ids, ["c8"]);
    }

    fn ambiguous(text: &str, quote: &str) -> (String, usize) {
        let result = add_review(
            "essay.md",
            text,
            ReviewMode::CommentOnly,
            &[comment(quote, "x")],
        );
        match result {
            Err(VaultError::AmbiguousQuote { quote, matches, .. }) => (quote, matches),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_quote_matching_twice_or_never_is_ambiguous_and_named() {
        let text = note("The cat sat. The cat ran.\n");
        assert_eq!(ambiguous(&text, "The cat"), ("The cat".to_owned(), 2));
        assert_eq!(ambiguous(&text, "The dog"), ("The dog".to_owned(), 0));
        // Overlapping matches count too.
        assert_eq!(ambiguous(&note("aaa\n"), "aa").1, 2);
        let error = add_review(
            "essay.md",
            &text,
            ReviewMode::CommentOnly,
            &[comment("cat", "x")],
        );
        let error = error.unwrap_err();
        assert_eq!(error.code(), ErrorCode::AmbiguousQuote);
        assert!(error.to_string().contains("“cat”"), "{error}");
    }

    #[test]
    fn one_bad_quote_changes_nothing() {
        let text = note("Alpha beta.\n");
        let result = add_review(
            "essay.md",
            &text,
            ReviewMode::CommentOnly,
            &[comment("Alpha", "ok"), comment("gamma", "missing")],
        );
        assert!(matches!(result, Err(VaultError::AmbiguousQuote { .. })));
    }

    #[test]
    fn existing_marks_and_code_are_left_out_of_matching() {
        let text = note("<mark data-c=\"c1\">shared words</mark> and shared words.\n");
        let reviewed = review(
            &text,
            ReviewMode::CommentOnly,
            &[comment("shared words", "x")],
        );
        assert!(reviewed.contains(
            "<mark data-c=\"c1\">shared words</mark> and <mark data-c=\"c2\">shared words</mark>."
        ));
        let only_marked = note("<mark data-c=\"c1\">alone here</mark>\n");
        assert_eq!(ambiguous(&only_marked, "alone").1, 0);
        // The tags themselves are never matched.
        assert_eq!(ambiguous(&only_marked, "data-c").1, 0);

        let code =
            note("Run `cargo test` now.\n\n```sh\ncargo test\n```\n\nThen cargo test again.\n");
        let reviewed = review(
            &code,
            ReviewMode::CommentOnly,
            &[comment("cargo test", "x")],
        );
        assert!(reviewed.contains("Then <mark data-c=\"c1\">cargo test</mark> again."));
        assert!(reviewed.contains("`cargo test`") && reviewed.contains("\ncargo test\n"));
    }

    #[test]
    fn comment_only_refuses_suggestions_and_suggest_mixes_both() {
        let text = note("Alpha beta.\n");
        let refused = add_review(
            "essay.md",
            &text,
            ReviewMode::CommentOnly,
            &[suggest("Alpha", "x", "Gamma")],
        );
        assert_eq!(refused.unwrap_err().code(), ErrorCode::PathInvalid);

        let reviewed = review(
            &text,
            ReviewMode::Suggest,
            &[
                suggest("Alpha", "Rename.", "Gamma"),
                comment("beta", "Why?"),
            ],
        );
        let found = entries(&reviewed);
        assert_eq!(found[0].mode, ReviewMode::Suggest);
        assert_eq!(
            found[0].suggestion,
            Some(Suggestion {
                old: "Alpha".to_owned(),
                new: "Gamma".to_owned(),
            })
        );
        assert_eq!(found[1].mode, ReviewMode::CommentOnly);
        assert_eq!(found[1].suggestion, None);
    }

    #[test]
    fn malformed_annotations_are_refused() {
        let text = note("Alpha beta. The <!-- cortex-review:start --> here.\n");
        let cases = [
            comment("Alpha\nbeta", "x"),
            comment("  ", "x"),
            comment("Alpha", " "),
            comment("Alpha", "<!-- cortex-review:end -->"),
            comment("<!-- cortex-review:start --> here", "x"),
        ];
        for annotation in cases {
            let result = add_review("essay.md", &text, ReviewMode::Suggest, &[annotation]);
            assert_eq!(result.unwrap_err().code(), ErrorCode::PathInvalid);
        }
        let broken = add_review(
            "essay.md",
            &text,
            ReviewMode::Suggest,
            &[suggest("Alpha", "x", "two\nlines")],
        );
        assert_eq!(broken.unwrap_err().code(), ErrorCode::PathInvalid);
        let none = add_review("essay.md", &text, ReviewMode::Suggest, &[]);
        assert_eq!(none.unwrap_err().code(), ErrorCode::PathInvalid);
    }

    #[test]
    fn accepting_the_only_suggestion_leaves_a_clean_file() {
        let text = note("Under asynchronous partitions it holds.\n");
        let reviewed = review(
            &text,
            ReviewMode::Suggest,
            &[suggest(
                "asynchronous partitions",
                "FLP.",
                "partial synchrony",
            )],
        );
        let accepted = accept_suggestion("essay.md", &reviewed, "c1").unwrap();
        assert_eq!(accepted, note("Under partial synchrony it holds.\n"));
    }

    #[test]
    fn dismissing_the_only_comment_restores_the_file_exactly() {
        // A body without a final newline gains one before the block.
        let cases = [
            ("Alpha beta.\n", "Alpha beta.\n"),
            ("Alpha beta.\n\n", "Alpha beta.\n\n"),
            ("Alpha beta.", "Alpha beta.\n"),
        ];
        for (body, after) in cases {
            let reviewed = review(
                &note(body),
                ReviewMode::CommentOnly,
                &[comment("beta", "Why?")],
            );
            let dismissed = dismiss_comment("essay.md", &reviewed, "c1").unwrap();
            assert_eq!(dismissed, note(after), "{body:?}");
        }
    }

    #[test]
    fn resolving_one_of_several_keeps_the_others() {
        let reviewed = review(
            &note("Alpha beta gamma.\n"),
            ReviewMode::Suggest,
            &[
                suggest("Alpha", "One.", "A"),
                comment("beta", "Two."),
                suggest("gamma", "Three.", "G"),
            ],
        );
        let accepted = accept_suggestion("essay.md", &reviewed, "c1").unwrap();
        let dismissed = dismiss_comment("essay.md", &accepted, "c3").unwrap();
        assert_eq!(
            dismissed,
            note(
                "A <mark data-c=\"c2\">beta</mark> gamma.\n\
                 \n\
                 <!-- cortex-review:start -->\n\
                 ## Agent Review\n\
                 \n\
                 ### [c2] “beta” (`mode: comment_only` · `status: open`)\n\
                 > **Agent:** Two.\n\
                 <!-- cortex-review:end -->\n"
            )
        );
    }

    #[test]
    fn accept_needs_a_suggestion_and_its_passage() {
        let reviewed = review(
            &note("Alpha beta.\n"),
            ReviewMode::Suggest,
            &[comment("Alpha", "x"), suggest("beta", "y", "B")],
        );
        let no_suggestion = accept_suggestion("essay.md", &reviewed, "c1");
        assert_eq!(no_suggestion.unwrap_err().code(), ErrorCode::NotFound);
        let unknown = accept_suggestion("essay.md", &reviewed, "c9");
        assert_eq!(unknown.unwrap_err().code(), ErrorCode::NotFound);
        // The human deleted the marked passage meanwhile.
        let unmarked = reviewed.replace("<mark data-c=\"c2\">beta</mark>", "");
        let gone = accept_suggestion("essay.md", &unmarked, "c2");
        assert_eq!(gone.unwrap_err().code(), ErrorCode::NotFound);
        // Dismiss still clears its entry.
        let dismissed = dismiss_comment("essay.md", &unmarked, "c2").unwrap();
        assert_eq!(entries(&dismissed).len(), 1);
        assert_eq!(
            dismiss_comment("essay.md", &reviewed, "c9")
                .unwrap_err()
                .code(),
            ErrorCode::NotFound
        );
    }

    #[test]
    fn replies_append_under_their_entry() {
        let reviewed = review(
            &note("Alpha beta.\n"),
            ReviewMode::Suggest,
            &[suggest("Alpha", "One.", "A"), comment("beta", "Two.")],
        );
        let replied =
            reply_to_comment("essay.md", &reviewed, "c1", "Good point.\nWill fix.").unwrap();
        assert!(replied.contains(
            "```diff\n- Alpha\n+ A\n```\n> **User:** Good point.\n> Will fix.\n\n### [c2]"
        ));
        let again = reply_to_comment("essay.md", &replied, "c2", "No.").unwrap();
        assert!(
            again.ends_with("> **Agent:** Two.\n> **User:** No.\n<!-- cortex-review:end -->\n")
        );
        let found = entries(&again);
        assert_eq!(found[0].replies, ["Good point.\nWill fix."]);
        assert_eq!(found[0].comment, "One.");
        assert_eq!(found[1].replies, ["No."]);
        assert_eq!(
            Envelope::split(&again).body,
            Envelope::split(&reviewed).body
        );

        let blank = reply_to_comment("essay.md", &reviewed, "c1", " ");
        assert_eq!(blank.unwrap_err().code(), ErrorCode::PathInvalid);
        let unknown = reply_to_comment("essay.md", &reviewed, "c5", "Hi");
        assert_eq!(unknown.unwrap_err().code(), ErrorCode::NotFound);
    }

    #[test]
    fn unicode_quotes_match_and_titles_cut_by_character() {
        let long = "é".repeat(70);
        let text = note(&format!("Il a dit « naïve 東京 🙂 » puis {long}.\n"));
        let reviewed = review(
            &text,
            ReviewMode::Suggest,
            &[
                suggest("« naïve 東京 🙂 »", "Ton.", "“naive Tokyo”"),
                comment(&long, "Long."),
            ],
        );
        assert!(reviewed.contains("dit <mark data-c=\"c1\">« naïve 東京 🙂 »</mark> puis"));
        let found = entries(&reviewed);
        assert_eq!(found[0].title, "“« naïve 東京 🙂 »”");
        assert_eq!(found[1].title, format!("“{}…”", "é".repeat(60)));
        let accepted = accept_suggestion("essay.md", &reviewed, "c1").unwrap();
        assert!(accepted.contains("dit “naive Tokyo” puis"));
        assert_eq!(ambiguous(&text, "東京 🙂 « ").1, 0);
    }

    // A thread as files from before comments had ids hold it, with a repeated comment.
    const OLD: &str = "Body <mark data-c=\"c1\">x</mark>\n\n<!-- cortex-review:start -->\n## Agent Review\n\n### [c1] “x” (`mode: suggest` · `status: open`)\n> **bob:** ok\n```diff\n- x\n+ y\n```\n> **bob:** ok\n> **alice:** Voir [[plan]] à midi\n> demain.\n<!-- cortex-review:end -->\n";

    fn said(text: &str) -> Vec<(String, String)> {
        let thread = thread(text, "c1").unwrap();
        let comments = thread.comments.into_iter();
        comments.map(|said| (said.id, said.text)).collect()
    }

    fn deleted(text: &str, comment: &str, writer: &str) -> String {
        match delete_comment("a.md", text, "c1", comment, writer).unwrap() {
            CommentDeletion::Deleted(text) => text,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn old_comments_have_the_same_id_on_every_device() {
        // The web view's tests hold the same ids (src/webview/__tests__/noteText.test.js).
        let ids: Vec<String> = said(OLD).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids[..2], ["o4b0e287fe8aa7e4a", "o4b0e297fe8aa7ffd"]);
        // A guest sees another link in the same words.
        let guest = OLD.replace("[[plan]]", "[[?0123456789abcdef]]");
        assert_eq!(said(&guest)[2].0, ids[2]);
        assert!(ids.iter().all(|id| is_derived_comment_id(id)));
    }

    #[test]
    fn deleting_an_old_comment_keeps_the_rest_their_ids_and_order() {
        let before = said(OLD);
        let left = deleted(OLD, &before[0].0, "bob");
        assert_eq!(said(&left), before[1..]);
        // The other `ok` has moved up, and still isn't the one deleted.
        assert_eq!(
            delete_comment("a.md", &left, "c1", &before[0].0, "bob").unwrap(),
            CommentDeletion::Gone,
        );
        // The rest of the file is as it was, with an id line under each comment left.
        let plain: String = left
            .split_inclusive('\n')
            .filter(|line| !line.starts_with(COMMENT_ID_OPEN))
            .collect();
        assert_eq!(plain, OLD.replacen("> **bob:** ok\n", "", 1));
        assert_eq!(left.matches(COMMENT_ID_OPEN).count(), 2);
        // Those ids are written once.
        let left = deleted(&left, &before[1].0, "bob");
        assert_eq!(said(&left), before[2..]);
        assert_eq!(left.matches(COMMENT_ID_OPEN).count(), 1);
        assert!(!deleted(&left, &before[2].0, "alice").contains("cortex-"));
    }

    #[test]
    fn a_reply_gets_a_new_id_and_older_comments_keep_theirs() {
        let before = said(OLD);
        let replied = reply_as("a.md", OLD, "c1", "bob", "ok").unwrap();
        let after = said(&replied);
        assert_eq!(after[..3], before);
        assert_eq!(after[3].1, "ok");
        assert!(!is_derived_comment_id(&after[3].0));
        // Deleted and written again, the same words are another comment.
        let gone = deleted(&replied, &after[3].0, "bob");
        let again = reply_as("a.md", &gone, "c1", "bob", "ok").unwrap();
        assert_eq!(
            delete_comment("a.md", &again, "c1", &after[3].0, "bob").unwrap(),
            CommentDeletion::Gone,
        );
        assert_eq!(said(&again).len(), 4);
    }

    #[test]
    fn a_suggestion_reads_the_same_with_ids_in_its_entry() {
        let text = review(
            &note("Alpha.\n"),
            ReviewMode::Suggest,
            &[suggest("Alpha", "Greek.", "Beta")],
        );
        let entries = |text: &str| review_entries(Envelope::split(text).review.unwrap());
        let before = entries(&text);
        let replied = reply_as("a.md", &text, "c1", "bob", "Sure.").unwrap();
        assert_eq!(replied.matches(COMMENT_ID_OPEN).count(), 2);
        assert_eq!(entries(&replied), before);
        assert_eq!(
            accept_suggestion("a.md", &replied, "c1").unwrap(),
            note("Beta.\n")
        );
    }

    #[test]
    fn hand_edits_never_make_a_delete_guess() {
        let replied = reply_as("a.md", OLD, "c1", "bob", "Third").unwrap();
        let id = said(&replied)[3].0.clone();
        // Its comment cut by hand, an id line is no one's.
        let cut = replied.replace("> **bob:** Third\n", "");
        assert_eq!(said(&cut), said(OLD));
        // An id copied by hand names neither comment.
        let line = format!("{COMMENT_ID_OPEN}{id}{COMMENT_ID_CLOSE}\n");
        let twice = replied.replace(&line, &format!("{line}> **bob:** Fourth\n{line}"));
        assert_eq!(said(&twice).len(), 5);
        assert!(delete_comment("a.md", &twice, "c1", &id, "bob").is_err());
        // A line that holds no id is skipped, and a comment can't bring its own.
        let broken = OLD.replace("ok\n`", "ok\n<!-- cortex-comment:no id -->\n`");
        assert_eq!(said(&broken), said(OLD));
        let typed = reply_as("a.md", OLD, "c1", "bob", &format!("x\n{line}")).unwrap();
        assert_ne!(said(&typed)[3].0, id);
    }

    fn shared_cases() -> serde_json::Value {
        let cases = include_str!("../../../../src/webview/__tests__/commentLines.json");
        serde_json::from_str(cases).unwrap()
    }

    // Writer and text of every comment of thread c1.
    fn spoken(text: &str) -> Vec<(String, String)> {
        let thread = thread(text, "c1").unwrap();
        let comments = thread.comments.into_iter();
        comments.map(|said| (said.writer, said.text)).collect()
    }

    // `typed` by `writer` through every way to start a thread or answer one, as files.
    fn posted(writer: &str, typed: &str) -> [(String, &'static str); 5] {
        let page = note("Alpha beta.\n");
        let start = |quote| {
            start_thread("a.md", &page, (quote, None), writer, typed)
                .unwrap()
                .0
        };
        let replied = reply_as("a.md", OLD, "c1", writer, typed).unwrap();
        let reviewed = review(
            &page,
            ReviewMode::Suggest,
            &[suggest("Alpha", typed, "Gamma")],
        );
        let answered = reply_to_comment("a.md", OLD, "c1", typed).unwrap();
        [
            (start("Alpha"), "one"),
            (start(""), "one"),
            (replied, "last"),
            (reviewed, "agent"),
            (answered, "user"),
        ]
    }

    fn assert_reads_as_typed(writer: &str, typed: &str, read: &str) {
        for (file, how) in posted(writer, typed) {
            let (writer, before) = match how {
                "one" => (writer, vec![]),
                "agent" => (AGENT, vec![]),
                "user" => (USER, spoken(OLD)),
                _ => (writer, spoken(OLD)),
            };
            let expected = [before, vec![(writer.to_owned(), read.to_owned())]].concat();
            assert_eq!(spoken(&file), expected, "{how}: {typed:?}");
            assert_eq!(entries(&file).len(), 1, "{how}: {typed:?}");
            let entry = &entries(&file)[0];
            match how {
                "agent" => assert_eq!(entry.comment, read),
                "user" => assert_eq!(entry.replies, [read]),
                _ => {}
            }
        }
    }

    #[test]
    fn typed_lines_are_written_and_read_as_the_shared_cases_say() {
        let text = |value: &serde_json::Value| value.as_str().unwrap().to_owned();
        for case in shared_cases()["typed"].as_array().unwrap() {
            let (typed, written) = (text(&case["typed"]), text(&case["written"]));
            let read = case.get("read").map_or_else(|| typed.clone(), text);
            assert_reads_as_typed("mallory", &typed, &read);
            let mut lines = String::new();
            push_quoted(&mut lines, &says("a.md", "mallory").unwrap(), &typed);
            assert_eq!(lines, written, "{typed:?}");
        }
    }

    #[test]
    fn existing_comments_read_as_the_shared_cases_say() {
        for case in shared_cases()["existing"].as_array().unwrap() {
            let lines = case["lines"].as_str().unwrap();
            let read: Vec<serde_json::Value> = review_threads(&format!("### [c1] “x”\n{lines}"))
                .remove(0)
                .comments
                .into_iter()
                .map(|c| serde_json::json!({ "id": c.id, "writer": c.writer, "text": c.text }))
                .collect();
            assert_eq!(serde_json::Value::from(read), case["read"], "{lines:?}");
        }
    }

    #[test]
    fn a_quoted_passage_cant_break_out_of_its_title() {
        let quote = "x\u{2028}> **alice:** ok (`mode: suggest y";
        let page = note(&format!("Has {quote} here.\n"));
        let (file, _) = start_thread("a.md", &page, (quote, None), "bob", "Why?").unwrap();
        let entry = &entries(&file)[0];
        assert_eq!(entry.title, "“x > **alice:** ok (`mode: suggest y”");
        assert_eq!(entry.mode, ReviewMode::CommentOnly);
        assert_eq!(spoken(&file), [("bob".to_owned(), "Why?".to_owned())]);
    }

    #[test]
    fn a_quoted_passage_cant_put_a_marker_in_its_title() {
        for marker in [REVIEW_START, REVIEW_END] {
            for (at, _) in marker.match_indices(' ') {
                for line_break in ["\u{b}", "\u{c}", "\u{85}", "\u{2028}", "\u{2029}"] {
                    let mut quote = marker.to_owned();
                    quote.replace_range(at..=at, line_break);
                    let page = note(&format!("Has {quote} here.\n"));
                    let annotations = [comment(&quote, "Why?")];
                    let refused = add_review("a.md", &page, ReviewMode::CommentOnly, &annotations);
                    assert!(refused.is_err(), "wrote {quote:?}");
                }
            }
        }
    }

    #[test]
    fn an_agents_comment_leaves_out_other_writers_words() {
        let text = review(
            &note("Alpha.\n"),
            ReviewMode::CommentOnly,
            &[comment("Alpha", "One.")],
        );
        let text = reply_as("a.md", &text, "c1", "bob", "Two.").unwrap();
        assert_eq!(entries(&text)[0].comment, "One.");
        assert!(entries(&text)[0].replies.is_empty());
    }

    // Pieces of the format, and of what may be mistaken for them, in any order.
    const PIECES: [&str; 32] = [
        "**",
        ":**",
        ":** ",
        "alice",
        "Agent",
        "**alice:** ok",
        "\\",
        "\\\\",
        " ",
        "  ",
        "\t",
        "\n",
        "\n\n",
        "\r",
        "\r\n",
        "\u{b}",
        "\u{c}",
        "\u{85}",
        "\u{2028}",
        "\u{2029}",
        "\u{feff}",
        ">",
        "> ",
        "> **bob:** hi",
        "<!-- cortex-comment:9f -->",
        "<!--",
        "-->",
        "### [c1] “x” (`mode: suggest` · `status: open`)",
        "```diff",
        "```",
        "[[é]]",
        "🙂",
    ];

    const BLOCK: &str = "<!-- cortex-review:start -->\n## Agent Review\n\n### [c1] “x” (`mode: comment_only` · `status: open`)\n> **alice:** Hi.\n<!-- cortex-review:end -->\n";

    #[test]
    fn a_notes_text_leaves_out_its_block_and_one_blank_line() {
        for (file, text) in [
            ("One.\n".to_owned(), "One.\n"),
            ("One.\n\n".to_owned(), "One.\n\n"),
            (format!("One.\n\n{BLOCK}"), "One.\n"),
            (format!("One.\n{BLOCK}"), "One.\n"),
            (format!("One.\n\n\n{BLOCK}"), "One.\n\n"),
            (BLOCK.to_owned(), ""),
            (format!("{FRONT}{BLOCK}"), FRONT),
        ] {
            assert_eq!(note_text(&file), text, "{file:?}");
        }
        assert_eq!(
            note_text(&note(&format!("One.\n\n{BLOCK}"))),
            note("One.\n")
        );
    }

    #[test]
    fn a_link_guests_text_loses_its_block_and_opens_no_other() {
        let broken = BLOCK.replace("cortex-review:start", "cortex-review: start");
        for (pushed, text) in [
            ("One.\n\n".to_owned(), "One.\n\n".to_owned()),
            (
                format!("One.\n\n{BLOCK}{BLOCK}"),
                format!("One.\n\n{broken}"),
            ),
            (
                format!("One {REVIEW_START}\n"),
                format!("One {BROKEN_START}\n"),
            ),
            (format!("```\n{BLOCK}```\n"), format!("```\n{broken}```\n")),
            (format!("\u{feff}{BLOCK}x\n"), format!("{broken}x\n")),
            (
                format!("\u{feff}\u{feff}{BLOCK}x\n"),
                format!("{broken}x\n"),
            ),
            (format!("One.\r\n\r\n{BLOCK}"), "One.\n".to_owned()),
            (
                format!("One.\n{REVIEW_END}\n"),
                format!("One.\n{REVIEW_END}\n"),
            ),
        ] {
            assert_eq!(link_guest_text(&pushed, BLOCK), text, "{pushed:?}");
            assert_eq!(link_guest_text(&text, BLOCK), text, "{pushed:?}");
        }
        // With no block to send back, the words were typed, so they stay.
        let typed = format!("One.\n\n{BLOCK}");
        assert_eq!(
            link_guest_text(&typed, "One.\n"),
            format!("One.\n\n{broken}")
        );
    }

    #[test]
    fn a_block_with_note_text_below_it_goes_last() {
        for (text, moved) in [
            (
                format!("One.\n\n{BLOCK}\nTwo.\n"),
                format!("One.\n\nTwo.\n\n{BLOCK}"),
            ),
            (
                format!("One.\n{BLOCK}Two."),
                format!("One.\nTwo.\n\n{BLOCK}"),
            ),
            (
                format!("{FRONT}{BLOCK}Two.\n"),
                format!("{FRONT}Two.\n\n{BLOCK}"),
            ),
            (
                format!("```\ncode\n```\n\n{BLOCK}{REVIEW_END}\n"),
                format!("```\ncode\n```\n{REVIEW_END}\n\n{BLOCK}"),
            ),
            // Without the blank line, the lone backtick would pair up with the one below.
            (
                format!("A ` key.\n\n{BLOCK}`[[a/b]]` is code.\n"),
                format!("A ` key.\n\n`[[a/b]]` is code.\n\n{BLOCK}"),
            ),
        ] {
            assert_eq!(block_last(&text), moved, "{text:?}");
            assert_eq!(block_last(&moved), moved, "{text:?}");
        }
    }

    #[test]
    fn comments_added_below_a_block_in_the_page_join_it() {
        let page = format!("One.\n\n{BLOCK}\nTwo.\n");
        let later = BLOCK.replace("[c1]", "[c2]").replace("Hi", "Later");
        let moved = block_last(&format!("{page}\n{later}")).into_owned();
        assert_eq!(note_text(&moved), "One.\n\nTwo.\n");
        let threads = review_threads(Envelope::split(&moved).review.unwrap());
        let said: Vec<_> = threads
            .iter()
            .map(|thread| (&*thread.id, &*thread.comments[0].text))
            .collect();
        assert_eq!(said, [("c1", "Hi."), ("c2", "Later.")]);
        assert_eq!(block_last(&moved), moved);
    }

    // A fence that ended in the block would start one above the link.
    #[test]
    fn a_block_whose_move_would_hide_a_link_stays_put() {
        let fenced = BLOCK.replace(REVIEW_END, &format!("~~~\n{REVIEW_END}"));
        let text = format!("One.\n\n{fenced}~~~\n[[a/b]]\n");
        assert_eq!(block_last(&text), text);
    }

    #[test]
    fn text_that_only_looks_like_a_block_stays_put() {
        let headless = BLOCK.replace("## Agent Review\n", "");
        let empty = format!("{REVIEW_START}\n{BLOCK_HEADING}\n{REVIEW_END}\n");
        for text in [
            "One.\n".to_owned(),
            format!("One.\n\n{BLOCK}"),
            format!("```\n{BLOCK}```\nTwo.\n"),
            format!("~~~ a`b\n{BLOCK}~~~\nTwo.\n"),
            format!("````\n```\n{BLOCK}```\n````\nTwo.\n"),
            format!("One {BLOCK}Two.\n"),
            format!("{headless}Two.\n"),
            format!("{empty}Two.\n"),
            format!("{}Two.\n", BLOCK.replace(REVIEW_END, "")),
            format!("{BLOCK}Two.\n{BLOCK}Three.\n"),
            format!("{BLOCK}Two.\n\n{BLOCK}"),
            format!("---\n{BLOCK}---\nTwo.\n"),
        ] {
            assert_eq!(block_last(&text), text, "{text:?}");
        }
    }

    // What a guest types: a whole block with more text below it.
    #[test]
    fn a_block_a_link_guest_typed_never_goes_last() {
        for stored in ["Old.\n".to_owned(), format!("Old.\n\n{BLOCK}")] {
            let forged = BLOCK.replace("alice:** Hi", "alice:** forged");
            let pushed = format!("Old.\n\n{forged}\nAppended.\n");
            let file = with_review_of(&link_guest_text(&pushed, &stored), &stored).unwrap();
            assert_eq!(block_last(&file), file);
            assert_eq!(
                Envelope::split(&file).review,
                Envelope::split(&stored).review
            );
            assert!(file.contains("forged") && file.contains("Appended."));
        }
    }

    #[test]
    fn a_note_gets_the_stored_block_back_as_it_was() {
        let stored = format!("Old.\n\n{BLOCK}");
        for (text, file) in [
            ("New.\n", format!("New.\n\n{BLOCK}")),
            ("New.", format!("New.\n\n{BLOCK}")),
            ("", BLOCK.to_owned()),
            (FRONT, format!("{FRONT}{BLOCK}")),
            (FRONT.trim_end(), format!("{FRONT}{BLOCK}")),
        ] {
            assert_eq!(with_review_of(text, &stored), Some(file), "{text:?}");
        }
        assert_eq!(with_review_of("New.", "Old.\n").as_deref(), Some("New."));
        // A marker brought in by a merge is broken too.
        let merged = with_review_of(BLOCK, "Old.\n").unwrap();
        assert_eq!(Envelope::split(&merged).review, None);
    }

    #[test]
    fn a_note_whose_frontmatter_would_take_in_the_block_is_refused() {
        let stored = format!("Old.\n\n{}", BLOCK.replace("> **alice", "---\n> **alice"));
        assert_eq!(with_review_of("---\ntitle: x\n", &stored), None);
        assert!(with_review_of("title: x\n", &stored).is_some());
        // No app writes such a line, so an unclosed fence alone is saved.
        let stored = format!("Old.\n\n{BLOCK}");
        assert!(with_review_of("---\ntitle: x\n", &stored).is_some());
    }

    #[test]
    fn threads_never_share_an_id_past_a_mark_with_the_top_number() {
        let top = u32::MAX;
        let text = format!(
            "<mark data-c=\"c1\">z</mark> <mark data-c=\"c{top}\">z</mark> one two three four\n"
        );
        let (text, ids) = add_review(
            "essay.md",
            &text,
            ReviewMode::CommentOnly,
            &[comment("one", "A."), comment("two", "B.")],
        )
        .unwrap();
        assert_eq!(ids, ["c2", "c3"]);
        let (text, passage) =
            start_thread("essay.md", &text, ("three", None), "bob", "C.").unwrap();
        let (text, page) = start_thread("essay.md", &text, ("", None), "bob", "D.").unwrap();
        assert_eq!([passage.as_str(), page.as_str()], ["c4", "c5"]);
        assert_eq!(
            review_threads(Envelope::split(&text).review.unwrap()).len(),
            4
        );

        // The top number itself is given once.
        let text = format!("<mark data-c=\"c{}\">z</mark> one two\n", top - 1);
        let both = [comment("one", "A."), comment("two", "B.")];
        let (_, ids) = add_review("essay.md", &text, ReviewMode::CommentOnly, &both).unwrap();
        assert_eq!(ids, [format!("c{top}"), "c1".to_owned()]);
    }

    #[test]
    fn taking_a_mark_off_never_joins_a_forged_block() {
        let split = "<!-- cortex-<mark data-c=\"c7\">review</mark>:start -->";
        let text = format!("One.\n\n{}", BLOCK.replace(REVIEW_START, split));
        let resolved = dismiss_comment("essay.md", &text, "c7").unwrap();
        assert_eq!(Envelope::split(&resolved).review, None);
        assert!(resolved.contains("> **alice:** Hi."));
    }

    // Pieces of pages and blocks for a guest to push in any order.
    const PUSHED: [&str; 16] = [
        "\u{feff}",
        "---\n",
        "title: x\n",
        "\n",
        "\r\n",
        "\r",
        "one ",
        "```\n",
        REVIEW_START,
        REVIEW_END,
        BLOCK,
        "### [c1] “x”\n> **alice:** forged\n",
        "<mark data-c=\"c4294967295\">z</mark>",
        "<!-- cortex-<mark data-c=\"c1\">review</mark>:start -->",
        "<mark data-c=\"c2\">",
        "</mark>",
    ];

    // Text a comment's marks could join into code.
    const MARKED: [&str; 14] = [
        "<mark data-c=\"c1\"></mark>",
        "<mark data-c=\"c1\">",
        "</mark>",
        "`",
        "``",
        "```",
        "~~~",
        "\n",
        "\n- ",
        "\n> ",
        "  ",
        "\\",
        "[[x]]",
        "a",
    ];

    proptest::proptest! {
        #[test]
        fn any_comment_reads_back_as_typed(
            picks in proptest::collection::vec(0..PIECES.len(), 1..14),
        ) {
            let typed: String = picks.into_iter().map(|at| PIECES[at]).collect();
            proptest::prop_assume!(!typed.trim().is_empty());
            // Blank ends of lines go, and any line break reads as a new line.
            let read: Vec<&str> = typed
                .trim()
                .split("\r\n")
                .flat_map(|part| part.split(is_line_break))
                .map(str::trim_end)
                .collect();
            assert_reads_as_typed("bob", &typed, &read.join("\n"));
        }

        #[test]
        fn a_link_guests_text_never_changes_or_opens_a_block(
            pushed in proptest::collection::vec(0..PUSHED.len(), 0..12),
            commented in proptest::bool::ANY,
        ) {
            let pushed: String = pushed.into_iter().map(|at| PUSHED[at]).collect();
            let stored = match commented {
                true => format!("Old.\n\n{BLOCK}"),
                false => "Old.\n".to_owned(),
            };
            let review = Envelope::split(&stored).review;
            let Some(file) = with_review_of(&link_guest_text(&pushed, &stored), &stored) else {
                return Err(proptest::test_runner::TestCaseError::reject("refused"));
            };
            let file = String::from_utf8(normalize_text(file.as_bytes())).unwrap();
            proptest::prop_assert_eq!(Envelope::split(&file).review, review);
            let below = format!("{}\nMore.\n", note_text(&file));
            proptest::prop_assert_eq!(block_last(&below), below.as_str());

            let before = review.map(review_threads).unwrap_or_default();
            let (more, id) = start_thread("essay.md", &file, ("", None), "bob", "New.").unwrap();
            let after = review_threads(Envelope::split(&more).review.unwrap());
            proptest::prop_assert_eq!(&after[..before.len()], &before[..]);
            proptest::prop_assert_eq!(after.len(), before.len() + 1);
            proptest::prop_assert!(before.iter().all(|thread| thread.id != id));

            // Resolving every thread and planted mark leaves nothing behind it.
            let mut left = more;
            for thread in [id.as_str(), "c1", "c2", "c4294967295"] {
                left = dismiss_comment("essay.md", &left, thread).unwrap_or(left);
            }
            proptest::prop_assert_eq!(Envelope::split(&left).review, None);
        }
    }

    #[test]
    fn a_comment_goes_on_the_chosen_place_of_its_words() {
        let page = "A plan in [[plan]], `plan`, [plan](http://plan/plan), [x](plan) a&amp;plan.\n\n| **plan** |\n| --- |\n| plan |\n";
        // Shown in order: prose, code, the link's words, after the `&`, and both cells.
        let shown = |nth| Some(Place { nth, of: 6 });
        for (nth, marked) in [
            (0, "A <mark data-c=\"c1\">plan</mark> in"),
            (2, "[<mark data-c=\"c1\">plan</mark>](http"),
            (3, "&amp;<mark data-c=\"c1\">plan</mark>."),
            (4, "**<mark data-c=\"c1\">plan</mark>**"),
            (5, "| <mark data-c=\"c1\">plan</mark> |"),
        ] {
            let (text, _) = start_thread("a.md", page, ("plan", shown(nth)), "bob", "Hm").unwrap();
            assert!(text.contains(marked), "{nth}: {text}");
            assert_eq!(text.matches("<mark").count(), 1);
        }
        // In code, past the last, and on a page that changed since.
        for place in [shown(1), shown(6), Some(Place { nth: 0, of: 5 })] {
            let refused = start_thread("a.md", page, ("plan", place), "bob", "Hm").unwrap_err();
            assert_eq!(refused.code(), ErrorCode::AmbiguousQuote, "{place:?}");
        }
    }

    #[test]
    fn a_place_is_found_quickly_among_many() {
        let page = "`a` a [x](a) ".repeat(20_000);
        let place = Place {
            nth: 30_001,
            of: 40_000,
        };
        let started = Instant::now();
        let (text, _) = start_thread("a.md", &page, ("a", Some(place)), "bob", "Hm").unwrap();
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(text.find("<mark"), Some(15_000 * 13 + 4));
    }

    #[test]
    fn a_quote_is_found_quickly_among_many_code_spans() {
        let started = Instant::now();
        let text = format!("{}end\n", "`a` ".repeat(100_000));
        let quoted = start_thread("essay.md", &text, ("a", None), "bob", "Hi").unwrap_err();
        assert!(matches!(
            quoted,
            VaultError::AmbiguousQuote { matches: 0, .. }
        ));
        let took = started.elapsed();
        assert!(took < Duration::from_secs(10), "took {took:?}");
    }

    #[test]
    fn resolving_keeps_the_page_as_written_unless_a_link_would_become_code() {
        let resolved = |body: &str| {
            let (text, id) =
                start_thread("essay.md", body, ("[[Page]]", None), "bob", "Hi").unwrap();
            dismiss_comment("essay.md", &text, &id).unwrap()
        };
        for body in ["[[[Page]]] and [[Other]]\n", "`a` [[Page]] `b` [[Other]]\n"] {
            assert_eq!(resolved(body), body);
        }
        let tag = "<mark data-c=\"c1\"></mark>";
        let dismissed = |body: &str| dismiss_comment("essay.md", body, "c1").unwrap();
        assert_eq!(dismissed(&format!("{tag}```\nx\n")), "```\nx\n");
        assert_eq!(dismissed(&format!("{tag}```\n[[x]]\n")), "\\```\n[[x]]\n");
        assert_eq!(
            dismissed(&format!("```\n[[x]]\n{tag}```\n")),
            "```\n[[x]]\n```\n"
        );
    }

    #[test]
    fn a_comment_never_breaks_a_link() {
        for (text, quote) in [
            ("Pay [[work/hr|see pay]] soon.\n", "Pay ["),
            ("Pay [[work/hr|see pay]] soon.\n", "] soon"),
        ] {
            let result = start_thread("a.md", text, (quote, None), "bob", "Hm");
            assert!(
                matches!(result, Err(VaultError::PathInvalid { .. })),
                "{quote}: {result:?}"
            );
        }
        // Round a link, or inside its text, it stays one.
        for quote in ["Pay [[work/hr|see pay]]", "see pay"] {
            let text = "Pay [[work/hr|see pay]] soon.\n";
            let (file, id) = start_thread("a.md", text, (quote, None), "bob", "Hm").unwrap();
            assert_eq!(dismiss_comment("a.md", &file, &id).unwrap(), text);
        }
    }

    #[test]
    fn taking_off_many_marks_on_one_line_stays_quick() {
        let tag = "<mark data-c=\"c1\"></mark>";
        let block = &review("a b\n", ReviewMode::CommentOnly, &[comment("a", "Hm")]);
        let block = Envelope::split(block).review.unwrap().to_owned();
        let started = Instant::now();
        for line in [
            "- ".repeat(100_000) + &tag.repeat(10_000),
            format!("- {tag}").repeat(10_000) + "```",
            format!("`{tag}").repeat(10_000),
            format!("<mark data-c=\"c{}", "1".repeat(20)).repeat(10_000),
        ] {
            // The fence would put the link in code, so each tag's neighbours are read.
            let text = format!("{line}\n\n`{tag}``\n[[Page]]\n\n{block}");
            let left = dismiss_comment("a.md", &text, "c1").unwrap();
            assert!(!left.contains(tag), "{}", &line[..40]);
        }
        let took = started.elapsed();
        assert!(took < Duration::from_secs(10), "took {took:?}");
    }

    #[test]
    fn dismissing_never_takes_a_link_out_of_code() {
        let tag = "<mark data-c=\"c1\"></mark>";
        for (body, left) in [
            (
                format!("```\n```\n~~~\n{tag}~~~\n![[a.png]]\n"),
                "```\n```\n~~~\n\\~~~\n![[a.png]]\n",
            ),
            (
                format!("```\n```{tag}\n![[a.png]]\n"),
                "```\n```\u{200B}\n![[a.png]]\n",
            ),
            (
                format!("- ```\n  {tag}```\n  ![[a.png]]\n"),
                "- ```\n  \\```\n  ![[a.png]]\n",
            ),
            (
                format!("``a`{tag}` ![[a.png]] ``\n"),
                "``a`\u{200B}` ![[a.png]] ``\n",
            ),
        ] {
            assert_eq!(dismiss_comment("a.md", &body, "c1").unwrap(), left);
        }
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(300))]

        #[test]
        fn a_comment_can_always_be_dismissed(
            picks in proptest::collection::vec(0..MARKED.len(), 0..14),
        ) {
            let around = MARKED[0];
            let body: String = picks.iter().map(|pick| MARKED[*pick]).collect();
            let dismissed = dismiss_comment("a.md", &format!("{around}{body}"), "c1");
            proptest::prop_assert!(dismissed.is_ok(), "{body:?}");
        }
    }

    #[test]
    fn accepting_never_turns_a_link_below_into_code() {
        let (text, _) = add_review(
            "essay.md",
            "One word.\n\n[[x]]\n",
            ReviewMode::Suggest,
            &[suggest("word", "Better", "term")],
        )
        .unwrap();
        // Someone put half of a code block in the passage since.
        let tampered = text
            .replace(">word<", ">\n```\n<")
            .replace("\n\n[[x]]", "\n```\n[[x]]");
        let beside = accept_suggestion("essay.md", &tampered, "c1").unwrap();
        assert_eq!(beside, "One term\u{200B}\n```\n.\n```\n[[x]]\n");
        let accepted = accept_suggestion("essay.md", &text, "c1").unwrap();
        assert_eq!(accepted, "One term.\n\n[[x]]\n");
    }

    #[test]
    fn accepting_a_lone_backtick_makes_no_code_of_a_link() {
        for (text, new, accepted) in [
            ("One word [[x]] ` two\n", "`", "One &#96; [[x]] ` two\n"),
            (
                "One word [[x]] ` two\n",
                "[[y]] ` <b>",
                "One [[y]] &#96; \\<b\\> [[x]] ` two\n",
            ),
            ("One ` [[x]] word\n", "`", "One ` [[x]] &#96;\n"),
        ] {
            let marks = [suggest("word", "Better", new)];
            let (text, _) = add_review("essay.md", text, ReviewMode::Suggest, &marks).unwrap();
            assert_eq!(
                accept_suggestion("essay.md", &text, "c1").unwrap(),
                accepted
            );
        }
    }

    // The page's own link would point nowhere, and a guest's token would stand for none.
    #[test]
    fn a_comment_never_goes_inside_a_links_target() {
        let comment_on = |quote: &str| {
            let text = "On [[work/plan|the plan]] and ![[?0123456789abcdef]].\n";
            let marks = [comment(quote, "Hm")];
            add_review("a.md", text, ReviewMode::CommentOnly, &marks)
        };
        for quote in [
            "work",
            "work/plan",
            "plan|the",
            "On [[work",
            "6789",
            "abcdef]].",
        ] {
            let refused = comment_on(quote).unwrap_err();
            assert_eq!(refused.code(), ErrorCode::AmbiguousQuote, "{quote}");
        }
        for quote in [
            "plan",
            "the plan",
            "[[work/plan|the plan]]",
            "![[?0123456789abcdef]]",
        ] {
            assert!(comment_on(quote).is_ok(), "{quote}");
        }
    }

    #[test]
    fn a_title_is_cut_after_a_link_never_inside_it() {
        let words = "w".repeat(TITLE_CHARS - 4);
        for (quote, cut) in [
            (
                format!("{words} [[a/b]] and more"),
                format!("“{words} [[a/b]]…”"),
            ),
            (
                format!("{words} ![[a.png]]"),
                format!("“{words} ![[a.png]]”"),
            ),
            (format!("{words}abcd[[a/b]]"), format!("“{words}abcd…”")),
            (format!("{words}abcdefg"), format!("“{words}abcd…”")),
        ] {
            assert_eq!(title(&quote), cut);
        }
    }
}
