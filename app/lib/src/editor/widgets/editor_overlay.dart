// What floats over the page: the formatting toolbar over a selection, the slash and
// page-link menus at the caret, and the panel a click opened. Each part listens to its own
// notifier on the controller, so none of them rebuilds the page or its rows.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../ui/keys.dart';
import '../../ui/kit/app_icons.dart';
import '../editor_controller.dart';
import '../inline_menu.dart';
import '../model/blocks.dart';
import '../model/folds.dart';
import '../model/table_ops.dart';
import 'floating_menu.dart';
import 'format_toolbar.dart';
import 'panel_editors.dart';
import 'spell_menu.dart';

class EditorOverlay extends StatelessWidget {
  const EditorOverlay({super.key, required this.editor, required this.moves});

  final EditorController editor;
  // Told as the page's lines move, so menus move with them.
  final Listenable moves;

  @override
  Widget build(BuildContext context) {
    return Stack(
      children: [
        Positioned.fill(
          child: FormatToolbar(editor: editor, moves: moves),
        ),
        Positioned.fill(
          child: _InlineMenuLayer(editor: editor, moves: moves),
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
  const _InlineMenuLayer({required this.editor, required this.moves});

  final EditorController editor;
  final Listenable moves;

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<InlineMenu?>(
      valueListenable: editor.inlineMenu,
      builder: (context, menu, _) {
        if (menu == null) return const SizedBox.shrink();
        return ListenableBuilder(
          listenable: moves,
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
                icon: AppIcons.page,
                hint: _folder(hit.path),
              ),
            if (menu.creates)
              MenuEntry(
                'Create “${menu.query.trim()}”',
                icon: AppIcons.newPage,
                hint: 'New sub-page',
              ),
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
          empty: switch (menu.search) {
            _ when slash => 'No blocks match',
            MenuSearch.failed => 'Couldn’t search your pages',
            _ when menu.query.trim().isEmpty => 'Type to find a page',
            _ => 'No pages match',
          },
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
    LanguagePanel(:final lineId) => LanguagePicker(editor: editor, lineId: lineId),
    CalloutPanel(:final frame) => CalloutEditor(editor: editor, frame: frame),
    MathPanel(:final lineId, :final offset) => MathEditor(
      editor: editor,
      lineId: lineId,
      offset: offset,
    ),
    LinkPanel() => LinkEditor(editor: editor),
    final SpellPanel spell => SpellMenu(editor: editor, panel: spell),
    TablePanel(:final lineId, :final row, :final column, :final side) => _TableMenu(
      editor: editor,
      lineId: lineId,
      row: row,
      column: column,
      side: side,
    ),
  };
}

class _TableMenu extends StatelessWidget {
  const _TableMenu({
    required this.editor,
    required this.lineId,
    required this.row,
    required this.column,
    required this.side,
  });

  final EditorController editor;
  final int lineId;
  final int row;
  final int column;
  final TableSide? side;

  // Room for both groups at once, so neither needs a scroll.
  static const _maxHeight = 600.0;

  @override
  Widget build(BuildContext context) {
    final entries = tableLineEntries(editor, lineId, row, column, side: side);
    if (entries.isEmpty) return const SizedBox.shrink();
    return KeyboardMenu(
      onClose: editor.closePanel,
      entries: entries,
      maxHeight: MediaQuery.textScalerOf(context).scale(_maxHeight),
    );
  }
}

// The Row and Column groups for cell (`row`, `column`) of table line `lineId`, as the
// cell's menu and the block menu list them (React's lineItems). What can't apply is greyed
// out; none when the table is gone. With a `side`, only that group, without its name.
List<MenuEntry> tableLineEntries(
  EditorController editor,
  int lineId,
  int row,
  int column, {
  TableSide? side,
}) {
  final node = editor.document.byId(lineId)?.node;
  if (node == null) return const [];
  void change(Map<String, Object?> Function(Map<String, Object?> table) change) {
    // The table may have changed since the menu opened.
    final now = editor.document.byId(lineId)?.node;
    if (now != null) editor.replaceAtom(lineId, change(now), typed: false);
  }

  final rowEntries = [
    MenuEntry(
      'Insert row above',
      icon: AppIcons.insertRowAbove,
      enabled: canInsertRowAbove(row),
      onPick: () => change((table) => addRow(table, row)),
    ),
    MenuEntry(
      'Insert row below',
      icon: AppIcons.insertRowBelow,
      onPick: () => change((table) => addRow(table, row + 1)),
    ),
    MenuEntry(
      'Move row up',
      icon: AppIcons.moveUp,
      enabled: canMoveRow(node, row, row - 1),
      onPick: () => change((table) => moveRow(table, row, row - 1)),
    ),
    MenuEntry(
      'Move row down',
      icon: AppIcons.moveDown,
      enabled: canMoveRow(node, row, row + 1),
      onPick: () => change((table) => moveRow(table, row, row + 1)),
    ),
    MenuEntry(
      'Duplicate row',
      icon: AppIcons.duplicate,
      onPick: () => change((table) => duplicateRow(table, row)),
    ),
    MenuEntry(
      'Clear contents',
      icon: AppIcons.clearContents,
      onPick: () => change((table) => clearRow(table, row)),
    ),
    MenuEntry(
      'Delete row',
      icon: AppIcons.delete,
      danger: true,
      enabled: canDeleteRow(node, row),
      onPick: () => change((table) => removeRow(table, row)),
    ),
  ];
  final columnEntries = [
    MenuEntry(
      'Insert column left',
      icon: AppIcons.insertColumnLeft,
      onPick: () => change((table) => addColumn(table, column)),
    ),
    MenuEntry(
      'Insert column right',
      icon: AppIcons.insertColumnRight,
      onPick: () => change((table) => addColumn(table, column + 1)),
    ),
    MenuEntry(
      'Move column left',
      icon: AppIcons.moveLeft,
      enabled: canMoveColumn(node, column - 1),
      onPick: () => change((table) => moveColumn(table, column, column - 1)),
    ),
    MenuEntry(
      'Move column right',
      icon: AppIcons.moveRight,
      enabled: canMoveColumn(node, column + 1),
      onPick: () => change((table) => moveColumn(table, column, column + 1)),
    ),
    MenuEntry(
      'Duplicate column',
      icon: AppIcons.duplicate,
      onPick: () => change((table) => duplicateColumn(table, column)),
    ),
    MenuEntry(
      'Clear contents',
      icon: AppIcons.clearContents,
      onPick: () => change((table) => clearColumn(table, column)),
    ),
    MenuEntry(
      'Delete column',
      icon: AppIcons.delete,
      danger: true,
      enabled: canDeleteColumn(node),
      onPick: () => change((table) => removeColumn(table, column)),
    ),
  ];
  return switch (side) {
    TableSide.row => rowEntries,
    TableSide.column => columnEntries,
    null => [
      const MenuEntry.heading('Row'),
      ...rowEntries,
      const MenuEntry.heading('Column'),
      ...columnEntries,
    ],
  };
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
            icon: AppIcons.turnInto,
            hint: '›',
            onPick: () => editor.openPanel(TurnIntoPanel(anchor, lineId)),
          ),
        if (canFold(doc, doc.indexOf(lineId)))
          MenuEntry(
            folded ? 'Expand section' : 'Collapse section',
            icon: folded ? AppIcons.expand : AppIcons.collapse,
            onPick: () => editor.toggleFold(lineId),
          ),
        if (moves) ...[
          MenuEntry(
            'Turn into page',
            icon: AppIcons.turnIntoPage,
            onPick: () => pages.turnIntoPage(lineId),
          ),
          MenuEntry('Move to…', icon: AppIcons.move, onPick: () => pages.moveTo(lineId)),
        ],
        MenuEntry(
          'Duplicate',
          icon: AppIcons.duplicate,
          hint: keyLabel('D'),
          onPick: () => editor.duplicate(lineId),
        ),
        MenuEntry(
          'Copy as text',
          icon: AppIcons.copyAsText,
          onPick: () => Clipboard.setData(ClipboardData(text: editor.blockMarkdown(lineId))),
        ),
        MenuEntry(
          'Move up',
          icon: AppIcons.moveUp,
          hint: keyLabel('↑', shift: true),
          onPick: () => editor.moveBlockStep(lineId, -1),
        ),
        MenuEntry(
          'Move down',
          icon: AppIcons.moveDown,
          hint: keyLabel('↓', shift: true),
          onPick: () => editor.moveBlockStep(lineId, 1),
        ),
        MenuEntry(
          'Delete',
          icon: AppIcons.delete,
          danger: true,
          onPick: () => editor.deleteBlockAt(lineId),
        ),
      ],
    );
  }
}

const blockTypeNames = {
  BlockType.text: ('Text', AppIcons.blockText),
  BlockType.heading1: ('Heading 1', AppIcons.blockHeading),
  BlockType.heading2: ('Heading 2', AppIcons.blockHeading),
  BlockType.heading3: ('Heading 3', AppIcons.blockHeading),
  BlockType.bulletList: ('Bulleted list', AppIcons.blockBulletList),
  BlockType.orderedList: ('Numbered list', AppIcons.blockNumberedList),
  BlockType.taskList: ('To-do list', AppIcons.blockTodoList),
  BlockType.toggle: ('Toggle', AppIcons.blockToggle),
  BlockType.quote: ('Quote', AppIcons.blockQuote),
  BlockType.callout: ('Callout', AppIcons.blockCallout),
  BlockType.code: ('Code', AppIcons.blockCode),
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
          if (canTurnInto(editor.document, index, type))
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
