// What floats over the page: the formatting toolbar over a selection, the slash and
// page-link menus at the caret, and the panel a click opened. Each part listens to its own
// notifier on the controller, so none of them rebuilds the page or its rows.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../ui/keys.dart';
import '../../ui/tokens.dart';
import '../editor_controller.dart';
import '../inline_menu.dart';
import '../model/blocks.dart';
import '../model/folds.dart';
import '../model/line.dart';
import '../model/table_ops.dart';
import 'floating_menu.dart';
import 'format_toolbar.dart';
import 'math_error.dart';
import 'math_view.dart';
import 'spell_menu.dart';

class EditorOverlay extends StatelessWidget {
  const EditorOverlay({super.key, required this.editor, required this.scroll});

  final EditorController editor;
  // Menus move with the page as it scrolls.
  final ScrollController scroll;

  @override
  Widget build(BuildContext context) {
    return Stack(
      children: [
        Positioned.fill(
          child: FormatToolbar(editor: editor, scroll: scroll),
        ),
        Positioned.fill(
          child: _InlineMenuLayer(editor: editor, scroll: scroll),
        ),
        Positioned.fill(child: _PanelLayer(editor: editor)),
      ],
    );
  }
}

// A global rect in the coordinates of the overlay holding `context`: its mounted box,
// as a layer just built for a menu has none of its own yet.
Rect localRect(BuildContext context, Rect global) {
  final box = context.findAncestorRenderObjectOfType<RenderBox>();
  if (box == null || !box.hasSize) return global;
  return box.globalToLocal(global.topLeft) & global.size;
}

class _InlineMenuLayer extends StatelessWidget {
  const _InlineMenuLayer({required this.editor, required this.scroll});

  final EditorController editor;
  final ScrollController scroll;

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<InlineMenu?>(
      valueListenable: editor.inlineMenu,
      builder: (context, menu, _) {
        if (menu == null) return const SizedBox.shrink();
        return ListenableBuilder(
          listenable: scroll,
          builder: (context, _) {
            final caret = editor.caretRect();
            if (caret == null) return const SizedBox.shrink();
            return Anchored(
              anchor: localRect(context, caret),
              child: SlashMenuCard(editor: editor, menu: menu),
            );
          },
        );
      },
    );
  }
}

// The slash menu's blocks, or the pages a page-link menu found.
class SlashMenuCard extends StatelessWidget {
  const SlashMenuCard({super.key, required this.editor, required this.menu});

  final EditorController editor;
  final InlineMenu menu;

  @override
  Widget build(BuildContext context) {
    final slash = menu.kind == MenuKind.slash;
    final entries = slash
        ? [for (final item in menu.items) MenuEntry(item.label, icon: item.icon)]
        : [
            for (final hit in menu.hits)
              MenuEntry(
                hit.title.isEmpty ? 'Untitled' : hit.title,
                icon: Icons.description_outlined,
                hint: _folder(hit.path),
              ),
            if (menu.creates)
              MenuEntry('Create “${menu.query.trim()}”', icon: Icons.add, hint: 'New sub-page'),
          ];
    final heading = slash ? 'Blocks' : (menu.embeds ? 'Embed a page' : 'Link to page');
    return Semantics(
      container: true,
      label: heading,
      child: MenuCard(
        child: MenuList(
          entries: entries,
          index: menu.index,
          heading: heading,
          empty: slash
              ? 'No blocks match'
              : (menu.query.trim().isEmpty ? 'Type to find a page' : 'No pages match'),
          onHighlight: editor.highlightMenu,
          onPick: editor.runMenu,
        ),
      ),
    );
  }

  static String? _folder(String path) {
    final parts = path.replaceFirst(RegExp(r'^[a-z]+:(?:[^/:]+:)?'), '').split('/');
    return parts.length > 1 ? parts[parts.length - 2] : null;
  }
}

class _PanelLayer extends StatelessWidget {
  const _PanelLayer({required this.editor});

  final EditorController editor;

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<EditorPanel?>(
      valueListenable: editor.panel,
      builder: (context, panel, _) {
        if (panel == null) return const SizedBox.shrink();
        // Placed from the layer's box, which is laid out; the Stack built below isn't yet.
        final anchor = localRect(context, panel.anchor);
        return Stack(
          children: [
            // A click outside closes it.
            Positioned.fill(
              child: GestureDetector(behavior: HitTestBehavior.opaque, onTap: editor.closePanel),
            ),
            Positioned.fill(
              child: Anchored(anchor: anchor, child: _panel(panel)),
            ),
          ],
        );
      },
    );
  }

  Widget _panel(EditorPanel panel) => switch (panel) {
    BlockMenuPanel(:final lineId, :final anchor, :final cell) => _BlockMenu(
      editor: editor,
      lineId: lineId,
      anchor: anchor,
      cell: cell,
    ),
    TurnIntoPanel(:final lineId) => _TurnIntoMenu(editor: editor, lineId: lineId),
    LanguagePanel(:final lineId) => _LanguagePicker(editor: editor, lineId: lineId),
    CalloutPanel(:final frame) => _CalloutEditor(editor: editor, frame: frame),
    MathPanel(:final lineId, :final offset) => _MathEditor(
      editor: editor,
      lineId: lineId,
      offset: offset,
    ),
    LinkPanel() => _LinkEditor(editor: editor),
    final SpellPanel spell => SpellMenu(editor: editor, panel: spell),
    TablePanel(:final lineId, :final row, :final column) => _TableMenu(
      editor: editor,
      lineId: lineId,
      row: row,
      column: column,
    ),
  };
}

class _TableMenu extends StatelessWidget {
  const _TableMenu({
    required this.editor,
    required this.lineId,
    required this.row,
    required this.column,
  });

  final EditorController editor;
  final int lineId;
  final int row;
  final int column;

  @override
  Widget build(BuildContext context) {
    final entries = tableLineEntries(editor, lineId, row, column);
    if (entries.isEmpty) return const SizedBox.shrink();
    return KeyboardMenu(onClose: editor.closePanel, entries: entries);
  }
}

// The Row and Column groups for cell (`row`, `column`) of table line `lineId`, as the
// cell's menu and the block menu list them (React's lineItems). What can't apply is greyed
// out; none when the table is gone.
List<MenuEntry> tableLineEntries(EditorController editor, int lineId, int row, int column) {
  final node = editor.document.byId(lineId)?.node;
  if (node == null) return const [];
  void change(Map<String, Object?> Function(Map<String, Object?> table) change) {
    // The table may have changed since the menu opened.
    final now = editor.document.byId(lineId)?.node;
    if (now != null) editor.replaceAtom(lineId, change(now), typed: false);
  }

  return [
    const MenuEntry.heading('Row'),
    MenuEntry(
      'Insert row above',
      icon: Icons.north,
      enabled: canInsertRowAbove(row),
      onPick: () => change((table) => addRow(table, row)),
    ),
    MenuEntry(
      'Insert row below',
      icon: Icons.south,
      onPick: () => change((table) => addRow(table, row + 1)),
    ),
    MenuEntry(
      'Duplicate row',
      icon: Icons.copy_all_outlined,
      onPick: () => change((table) => duplicateRow(table, row)),
    ),
    MenuEntry(
      'Clear contents',
      icon: Icons.format_clear,
      onPick: () => change((table) => clearRow(table, row)),
    ),
    MenuEntry(
      'Delete row',
      icon: Icons.delete_outline,
      danger: true,
      enabled: canDeleteRow(node, row),
      onPick: () => change((table) => removeRow(table, row)),
    ),
    const MenuEntry.heading('Column'),
    MenuEntry(
      'Insert column left',
      icon: Icons.west,
      onPick: () => change((table) => addColumn(table, column)),
    ),
    MenuEntry(
      'Insert column right',
      icon: Icons.east,
      onPick: () => change((table) => addColumn(table, column + 1)),
    ),
    MenuEntry(
      'Duplicate column',
      icon: Icons.copy_all_outlined,
      onPick: () => change((table) => duplicateColumn(table, column)),
    ),
    MenuEntry(
      'Clear contents',
      icon: Icons.format_clear,
      onPick: () => change((table) => clearColumn(table, column)),
    ),
    MenuEntry(
      'Delete column',
      icon: Icons.delete_outline,
      danger: true,
      enabled: canDeleteColumn(node),
      onPick: () => change((table) => removeColumn(table, column)),
    ),
  ];
}

class _BlockMenu extends StatelessWidget {
  const _BlockMenu({
    required this.editor,
    required this.lineId,
    required this.anchor,
    required this.cell,
  });

  final EditorController editor;
  final int lineId;
  final Rect anchor;
  // The table cell being edited when the menu opened, if any.
  final (int, int)? cell;

  @override
  Widget build(BuildContext context) {
    final doc = editor.document;
    final line = doc.byId(lineId);
    if (line == null) return const SizedBox.shrink();
    final pages = editor.pages;
    // Only blocks holding something become a page or move.
    final moves = pages != null && editor.blockTitle(lineId) != null;
    final folded = editor.isFolded(lineId);
    final cell = this.cell;
    final table = cell == null
        ? const <MenuEntry>[]
        : tableLineEntries(editor, lineId, cell.$1, cell.$2);
    return KeyboardMenu(
      onClose: editor.closePanel,
      entries: [
        // With a cell of this table being edited, its row and column too: the keyboard way
        // to them.
        if (table.isNotEmpty) ...[...table, const MenuEntry.heading('Actions')],
        if (line.isText)
          MenuEntry(
            'Turn into',
            icon: Icons.swap_horiz,
            hint: '›',
            onPick: () => editor.openPanel(TurnIntoPanel(anchor, lineId)),
          ),
        if (canFold(doc, doc.indexOf(lineId)))
          MenuEntry(
            folded ? 'Expand section' : 'Collapse section',
            icon: folded ? Icons.unfold_more : Icons.unfold_less,
            onPick: () => editor.toggleFold(lineId),
          ),
        if (moves) ...[
          MenuEntry(
            'Turn into page',
            icon: Icons.note_add_outlined,
            onPick: () => pages.turnIntoPage(lineId),
          ),
          MenuEntry(
            'Move to…',
            icon: Icons.drive_file_move_outline,
            onPick: () => pages.moveTo(lineId),
          ),
        ],
        MenuEntry(
          'Duplicate',
          icon: Icons.copy_all_outlined,
          hint: keyLabel('D'),
          onPick: () => editor.duplicate(lineId),
        ),
        MenuEntry(
          'Copy as text',
          icon: Icons.content_copy,
          onPick: () => Clipboard.setData(ClipboardData(text: editor.blockMarkdown(lineId))),
        ),
        MenuEntry(
          'Move up',
          icon: Icons.arrow_upward,
          hint: keyLabel('↑', shift: true),
          onPick: () => editor.moveBlockStep(lineId, -1),
        ),
        MenuEntry(
          'Move down',
          icon: Icons.arrow_downward,
          hint: keyLabel('↓', shift: true),
          onPick: () => editor.moveBlockStep(lineId, 1),
        ),
        MenuEntry(
          'Delete',
          icon: Icons.delete_outline,
          danger: true,
          onPick: () => editor.deleteBlockAt(lineId),
        ),
      ],
    );
  }
}

const blockTypeNames = {
  BlockType.text: ('Text', Icons.notes),
  BlockType.heading1: ('Heading 1', Icons.title),
  BlockType.heading2: ('Heading 2', Icons.title),
  BlockType.heading3: ('Heading 3', Icons.title),
  BlockType.bulletList: ('Bulleted list', Icons.format_list_bulleted),
  BlockType.orderedList: ('Numbered list', Icons.format_list_numbered),
  BlockType.taskList: ('To-do list', Icons.check_box_outlined),
  BlockType.toggle: ('Toggle', Icons.arrow_right),
  BlockType.quote: ('Quote', Icons.format_quote),
  BlockType.callout: ('Callout', Icons.info_outline),
  BlockType.code: ('Code', Icons.code),
};

class _TurnIntoMenu extends StatelessWidget {
  const _TurnIntoMenu({required this.editor, required this.lineId});

  final EditorController editor;
  final int lineId;

  @override
  Widget build(BuildContext context) {
    final index = editor.document.indexOf(lineId);
    if (index < 0) return const SizedBox.shrink();
    final now = blockTypeOf(editor.document, index);
    return KeyboardMenu(
      heading: 'Turn into',
      onClose: editor.closePanel,
      entries: [
        for (final MapEntry(key: type, value: (label, icon)) in blockTypeNames.entries)
          MenuEntry(
            label,
            icon: icon,
            checked: type == now,
            onPick: () => editor.turnBlockInto(lineId, type),
          ),
      ],
    );
  }
}

// lowlight's `common` languages, as the React editor highlights.
const codeLanguages = [
  'arduino',
  'bash',
  'c',
  'cpp',
  'csharp',
  'css',
  'diff',
  'go',
  'graphql',
  'ini',
  'java',
  'javascript',
  'json',
  'kotlin',
  'less',
  'lua',
  'makefile',
  'markdown',
  'objectivec',
  'perl',
  'php',
  'plaintext',
  'python',
  'r',
  'ruby',
  'rust',
  'scss',
  'shell',
  'sql',
  'swift',
  'typescript',
  'vbnet',
  'wasm',
  'xml',
  'yaml',
];

// A search field over the languages; Enter takes the first match.
class _LanguagePicker extends StatefulWidget {
  const _LanguagePicker({required this.editor, required this.lineId});

  final EditorController editor;
  final int lineId;

  @override
  State<_LanguagePicker> createState() => _LanguagePickerState();
}

class _LanguagePickerState extends State<_LanguagePicker> {
  final _query = TextEditingController();
  var _index = 0;

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  List<String> get _matches {
    final words = _query.text.trim().toLowerCase();
    return [
      if (words.isEmpty) 'none',
      for (final language in codeLanguages)
        if (language.contains(words)) language,
    ];
  }

  void _pick(String language) {
    widget.editor
      ..closePanel()
      ..setLanguage(widget.lineId, language == 'none' ? null : language);
  }

  @override
  Widget build(BuildContext context) {
    final matches = _matches;
    final current = widget.editor.document.byId(widget.lineId)?.attrs?['language'] as String?;
    return MenuCard(
      width: 220,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _PanelField(
            controller: _query,
            hint: 'Search languages',
            label: 'Code language',
            onChanged: (_) => setState(() => _index = 0),
            onSubmitted: () {
              if (matches.isNotEmpty) _pick(matches[_index.clamp(0, matches.length - 1)]);
            },
            onArrow: (step) {
              if (matches.isNotEmpty) setState(() => _index = (_index + step) % matches.length);
            },
            onClose: widget.editor.closePanel,
          ),
          Flexible(
            child: MenuList(
              entries: [
                for (final language in matches)
                  MenuEntry(
                    language == 'none' ? 'No language' : language,
                    checked: language == (current ?? 'none'),
                  ),
              ],
              index: _index,
              onHighlight: (at) => setState(() => _index = at),
              onPick: (at) => _pick(matches[at]),
            ),
          ),
        ],
      ),
    );
  }
}

// A one-line field in a panel: Enter submits, Esc closes, arrows move a list below it.
class _PanelField extends StatelessWidget {
  const _PanelField({
    required this.controller,
    required this.hint,
    required this.label,
    required this.onSubmitted,
    required this.onClose,
    this.onChanged,
    this.onArrow,
    this.mono = false,
  });

  final TextEditingController controller;
  final String hint;
  final String label;
  final VoidCallback onSubmitted;
  final VoidCallback onClose;
  final ValueChanged<String>? onChanged;
  final ValueChanged<int>? onArrow;
  final bool mono;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Focus(
      onKeyEvent: (node, event) {
        if (event is KeyUpEvent) return KeyEventResult.ignored;
        switch (event.logicalKey) {
          case LogicalKeyboardKey.escape:
            onClose();
          case LogicalKeyboardKey.arrowDown when onArrow != null:
            onArrow!(1);
          case LogicalKeyboardKey.arrowUp when onArrow != null:
            onArrow!(-1);
          default:
            return KeyEventResult.ignored;
        }
        return KeyEventResult.handled;
      },
      child: Padding(
        padding: const EdgeInsets.all(Space.xs),
        child: TextField(
          controller: controller,
          autofocus: true,
          onChanged: onChanged,
          onSubmitted: (_) => onSubmitted(),
          style: TextStyle(
            fontSize: Font.ui,
            color: palette.text,
            fontFamily: mono ? Font.mono : null,
            fontFamilyFallback: mono ? Font.monoFallback : null,
          ),
          cursorColor: palette.text,
          decoration: InputDecoration(
            isDense: true,
            hintText: hint,
            labelText: null,
            semanticCounterText: label,
            hintStyle: TextStyle(fontSize: Font.ui, color: palette.faint),
            contentPadding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.sm),
            filled: true,
            fillColor: palette.codeFill,
            border: OutlineInputBorder(
              borderRadius: BorderRadius.circular(Space.radiusSm),
              borderSide: BorderSide.none,
            ),
          ),
        ),
      ),
    );
  }
}

// A callout's kind and title.
class _CalloutEditor extends StatefulWidget {
  const _CalloutEditor({required this.editor, required this.frame});

  final EditorController editor;
  final Frame frame;

  @override
  State<_CalloutEditor> createState() => _CalloutEditorState();
}

class _CalloutEditorState extends State<_CalloutEditor> {
  late final _title = TextEditingController(text: widget.frame.attrs?['title'] as String? ?? '');
  late var _frame = widget.frame;

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  String get _kind => (_frame.attrs?['kind'] as String? ?? 'INFO').toUpperCase();

  void _set({String? kind, String? title}) {
    final attrs = {'kind': kind ?? _kind, 'title': title ?? _title.text};
    // The callout's lines hold a new frame with these attributes from now on.
    setState(() => _frame = widget.editor.setFrameAttrs(_frame, attrs) ?? _frame);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return MenuCard(
      width: 260,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _PanelField(
            controller: _title,
            hint: 'Title (Markdown)',
            label: 'Callout title',
            onChanged: (title) => _set(title: title),
            onSubmitted: widget.editor.closePanel,
            onClose: widget.editor.closePanel,
          ),
          for (final kind in calloutKinds)
            Semantics(
              button: true,
              selected: kind == _kind,
              label: _named(kind),
              excludeSemantics: true,
              child: InkWell(
                borderRadius: BorderRadius.circular(Space.radiusSm),
                onTap: () => _set(kind: kind),
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 6),
                  child: Row(
                    children: [
                      Icon(Icons.circle, size: 10, color: palette.callout(kind)),
                      const SizedBox(width: Space.sm),
                      Expanded(
                        child: Text(
                          _named(kind),
                          style: TextStyle(fontSize: Font.ui, color: palette.text),
                        ),
                      ),
                      if (kind == _kind) Icon(Icons.check, size: 15, color: palette.accent),
                    ],
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }

  static String _named(String kind) => kind[0] + kind.substring(1).toLowerCase();
}

// The TeX of an inline formula, previewed as it is typed.
class _MathEditor extends StatefulWidget {
  const _MathEditor({required this.editor, required this.lineId, required this.offset});

  final EditorController editor;
  final int lineId;
  final int offset;

  @override
  State<_MathEditor> createState() => _MathEditorState();
}

class _MathEditorState extends State<_MathEditor> {
  late final _tex = TextEditingController(text: _current);

  String get _current {
    final line = widget.editor.document.byId(widget.lineId);
    final atom = line?.inline.atoms[widget.offset]?.atom;
    return ((atom?['attrs'] as Map?)?['latex'] as String?) ?? '';
  }

  @override
  void dispose() {
    _tex.dispose();
    super.dispose();
  }

  void _done() {
    final tex = _tex.text;
    widget.editor.closePanel();
    if (tex.isEmpty) widget.editor.setInlineMath(widget.lineId, widget.offset, '');
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final result = layoutMath(widget.editor.backend, _tex.text, display: false);
    return MenuCard(
      width: 320,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _PanelField(
            controller: _tex,
            hint: 'TeX, e.g. e^{i\\pi} + 1 = 0',
            label: 'Inline math',
            mono: true,
            onChanged: (tex) {
              if (tex.isNotEmpty) widget.editor.setInlineMath(widget.lineId, widget.offset, tex);
              setState(() {});
            },
            onSubmitted: _done,
            onClose: _done,
          ),
          Padding(
            padding: const EdgeInsets.all(Space.sm),
            child: switch (result) {
              (layout: final layout?, error: _, detail: _) => Center(
                child: MathPaint(layout: layout, fontSize: Font.body, color: palette.text),
              ),
              (layout: _, error: final error, detail: final detail) => MathError(
                words: error ?? '',
                detail: detail,
              ),
            },
          ),
        ],
      ),
    );
  }
}

// The link on the selected text; empty takes it off.
class _LinkEditor extends StatefulWidget {
  const _LinkEditor({required this.editor});

  final EditorController editor;

  @override
  State<_LinkEditor> createState() => _LinkEditorState();
}

class _LinkEditorState extends State<_LinkEditor> {
  final _url = TextEditingController();
  String? _problem;

  @override
  void dispose() {
    _url.dispose();
    super.dispose();
  }

  void _apply() {
    if (widget.editor.setLink(_url.text)) {
      widget.editor.closePanel();
    } else {
      setState(() => _problem = 'Links start with http://, https:// or mailto:');
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return MenuCard(
      width: 320,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _PanelField(
            controller: _url,
            hint: 'https://…',
            label: 'Link',
            onSubmitted: _apply,
            onClose: widget.editor.closePanel,
          ),
          if (_problem != null)
            Semantics(
              liveRegion: true,
              child: Padding(
                padding: const EdgeInsets.fromLTRB(Space.sm, 0, Space.sm, Space.xs),
                child: Text(
                  _problem!,
                  style: TextStyle(fontSize: Font.small, color: palette.error),
                ),
              ),
            ),
        ],
      ),
    );
  }
}
