// The menus the editor floats over the page: the slash and page-link menus typed at the
// caret, and the panels a click opens (block menu, code language, callout kind, inline
// math, table cell). Their state lives on the controller so keys reach them from the line.
import 'package:flutter/material.dart';

import '../rust/api/app.dart';
import '../ui/kit/app_icons.dart';
import 'model/blocks.dart';
import 'model/line.dart';
import 'model/table_ops.dart' show TableSide;

enum MenuKind { slash, link }

// Where a page-link menu's search for its query stands. Until it answers, the pages listed are
// the last query's; `queued` once Enter was pressed meanwhile.
enum MenuSearch { answered, waiting, queued, failed }

const embedTrigger = '![[';

// A menu typed at the caret: `trigger` (`/`, `[[`, `![[` or `@`) stands at `start` in line
// `lineId`, and `query` is what follows it up to the caret.
@immutable
class InlineMenu {
  const InlineMenu({
    required this.kind,
    required this.lineId,
    required this.start,
    required this.trigger,
    this.query = '',
    this.index = 0,
    this.hits = const [],
    this.creates = false,
    this.search = MenuSearch.answered,
    this.left = const {},
  });

  final MenuKind kind;
  final int lineId;
  final int start;
  final String trigger;
  final String query;
  // The highlighted entry; -1 once the one chosen has left the list.
  final int index;
  // Pages found for a page-link menu's query.
  final List<SearchHit> hits;
  // Whether a page-link menu offers Create for a title no page has, after its hits.
  final bool creates;
  final MenuSearch search;
  // Slash items not offered here (Due date off a to-do, Page and File where none can be made).
  final Set<SlashAction> left;

  int get end => start + trigger.length + query.length;

  // A page-link menu typed as `![[` (or Embed a page) puts the page in as an embed.
  bool get embeds => trigger == embedTrigger;

  List<SlashItem> get items => kind == MenuKind.slash
      ? [
          for (final item in slashItemsFor(query))
            if (!left.contains(item.action)) item,
        ]
      : const [];

  int get count => kind == MenuKind.slash ? items.length : hits.length + (creates ? 1 : 0);

  bool get searching => search == MenuSearch.waiting || search == MenuSearch.queued;

  // This menu with the answer to its search. The entry highlighted stays the same page, or
  // Create, wherever it now is; the first one, as nobody chose it, stays the first.
  InlineMenu answeredWith(List<SearchHit> found, {required bool creates}) => copyWith(
    hits: found,
    creates: creates,
    search: MenuSearch.answered,
    index: index <= 0
        ? index
        : index < hits.length
        ? found.indexWhere((hit) => hit.path == hits[index].path)
        : (creates ? found.length : -1),
  );

  InlineMenu copyWith({
    String? query,
    int? index,
    List<SearchHit>? hits,
    bool? creates,
    MenuSearch? search,
  }) => InlineMenu(
    kind: kind,
    lineId: lineId,
    start: start,
    trigger: trigger,
    query: query ?? this.query,
    index: index ?? this.index,
    hits: hits ?? this.hits,
    creates: creates ?? this.creates,
    search: search ?? this.search,
    left: left,
  );
}

enum SlashAction {
  turnInto,
  divider,
  math,
  mermaid,
  table,
  pageLink,
  pageEmbed,
  page,
  file,
  dueDate,
}

// One block the slash menu puts in (the React app's slash items).
@immutable
class SlashItem {
  const SlashItem(this.label, this.icon, this.action, {this.type, this.keywords = const []});

  final String label;
  final IconData icon;
  final SlashAction action;
  // What `turnInto` makes.
  final BlockType? type;
  final List<String> keywords;

  bool matches(String query) {
    final words = query.trim().toLowerCase();
    return words.isEmpty ||
        label.toLowerCase().contains(words) ||
        keywords.any((keyword) => keyword.startsWith(words));
  }
}

const slashItems = [
  SlashItem(
    'Text',
    AppIcons.blockText,
    SlashAction.turnInto,
    type: BlockType.text,
    keywords: ['paragraph', 'plain'],
  ),
  SlashItem(
    'Heading 1',
    AppIcons.blockHeading,
    SlashAction.turnInto,
    type: BlockType.heading1,
    keywords: ['h1', 'title'],
  ),
  SlashItem(
    'Heading 2',
    AppIcons.blockHeading,
    SlashAction.turnInto,
    type: BlockType.heading2,
    keywords: ['h2', 'subtitle'],
  ),
  SlashItem(
    'Heading 3',
    AppIcons.blockHeading,
    SlashAction.turnInto,
    type: BlockType.heading3,
    keywords: ['h3'],
  ),
  SlashItem(
    'Bulleted list',
    AppIcons.blockBulletList,
    SlashAction.turnInto,
    type: BlockType.bulletList,
    keywords: ['bullet', 'ul', 'list'],
  ),
  SlashItem(
    'Numbered list',
    AppIcons.blockNumberedList,
    SlashAction.turnInto,
    type: BlockType.orderedList,
    keywords: ['number', 'ol', 'ordered'],
  ),
  SlashItem(
    'To-do list',
    AppIcons.blockTodoList,
    SlashAction.turnInto,
    type: BlockType.taskList,
    keywords: ['todo', 'task', 'checkbox'],
  ),
  SlashItem(
    'Due date',
    AppIcons.blockDate,
    SlashAction.dueDate,
    keywords: ['date', 'deadline', 'calendar', 'today', 'when'],
  ),
  SlashItem(
    'Toggle',
    AppIcons.blockToggle,
    SlashAction.turnInto,
    type: BlockType.toggle,
    keywords: ['details', 'collapse', 'fold'],
  ),
  SlashItem(
    'Quote',
    AppIcons.blockQuote,
    SlashAction.turnInto,
    type: BlockType.quote,
    keywords: ['blockquote', 'citation'],
  ),
  SlashItem(
    'Callout',
    AppIcons.blockCallout,
    SlashAction.turnInto,
    type: BlockType.callout,
    keywords: ['note', 'info', 'warning', 'tip'],
  ),
  SlashItem(
    'Divider',
    AppIcons.blockDivider,
    SlashAction.divider,
    keywords: ['hr', 'rule', 'line', 'separator'],
  ),
  SlashItem(
    'Code',
    AppIcons.blockCode,
    SlashAction.turnInto,
    type: BlockType.code,
    keywords: ['codeblock', 'snippet', 'pre'],
  ),
  SlashItem(
    'Math equation',
    AppIcons.math,
    SlashAction.math,
    keywords: ['math', 'latex', 'tex', 'formula', 'equation'],
  ),
  SlashItem(
    'Diagram',
    AppIcons.blockDiagram,
    SlashAction.mermaid,
    keywords: ['mermaid', 'diagram', 'flowchart', 'chart'],
  ),
  SlashItem(
    'Page',
    AppIcons.newSubPage,
    SlashAction.page,
    keywords: ['subpage', 'sub-page', 'new', 'child'],
  ),
  SlashItem(
    'Link to page',
    AppIcons.linkPage,
    SlashAction.pageLink,
    keywords: ['link', 'page', 'wikilink', 'mention'],
  ),
  SlashItem(
    'Image or file',
    AppIcons.attachment,
    SlashAction.file,
    keywords: ['image', 'picture', 'photo', 'pdf', 'attachment', 'upload'],
  ),
  SlashItem('Table', AppIcons.blockTable, SlashAction.table, keywords: ['grid', 'rows', 'columns']),
  SlashItem(
    'Embed a page',
    AppIcons.blockEmbed,
    SlashAction.pageEmbed,
    keywords: ['embed', 'page', 'transclude', 'include', 'section'],
  ),
];

List<SlashItem> slashItemsFor(String query) => [
  for (final item in slashItems)
    if (item.matches(query)) item,
];

// A menu or editor floating over the page, opened by a click at `anchor` (global).
sealed class EditorPanel {
  const EditorPanel(this.anchor);

  final Rect anchor;
}

// The block menu of the block at line `lineId`; for a table opened from a cell being
// edited, that cell's (`row`, `column`), whose Row and Column it lists too.
class BlockMenuPanel extends EditorPanel {
  const BlockMenuPanel(super.anchor, this.lineId, {this.cell});

  final int lineId;
  final (int, int)? cell;
}

// The block types the block at line `lineId` can turn into.
class TurnIntoPanel extends EditorPanel {
  const TurnIntoPanel(super.anchor, this.lineId);

  final int lineId;
}

// The language picker of code line `lineId`.
class LanguagePanel extends EditorPanel {
  const LanguagePanel(super.anchor, this.lineId);

  final int lineId;
}

// The kind and title of callout `frame`.
class CalloutPanel extends EditorPanel {
  const CalloutPanel(super.anchor, this.frame);

  final Frame frame;
}

// The TeX of the inline math at `offset` in line `lineId`.
class MathPanel extends EditorPanel {
  const MathPanel(super.anchor, this.lineId, this.offset);

  final int lineId;
  final int offset;
}

// Rows and columns around cell (`row`, `column`) of table line `lineId`; only its row or its
// column with a `side`.
class TablePanel extends EditorPanel {
  const TablePanel(super.anchor, this.lineId, this.row, this.column, {this.side});

  final int lineId;
  final int row;
  final int column;
  final TableSide? side;
}

// The link URL for the selection.
class LinkPanel extends EditorPanel {
  const LinkPanel(super.anchor);
}

// Suggestions for misspelled `word` at `range` of line `lineId`, with Add to dictionary and
// Ignore.
class SpellPanel extends EditorPanel {
  const SpellPanel(super.anchor, this.lineId, this.range, this.word);

  final int lineId;
  final TextRange range;
  final String word;
}
