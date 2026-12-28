// The editor's keys, seen by the focused line before its EditableText: what crosses lines,
// the undo log, open menus and whole blocks (Ctrl+Shift+Up/Down moves, Ctrl+D copies,
// Ctrl+/ opens the block menu), and Alt+Up/Down between review threads, is handled here; the
// rest (typing, moves within a line) is left to it. Nothing is handled while an input method
// composes.
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../ui/keys.dart';
import 'editor_controller.dart';
import 'inline_menu.dart';
import 'line_handle.dart';
import 'model/blocks.dart';
import 'model/inline.dart';
import 'model/line.dart';
import 'model/selection.dart';

KeyEventResult editorKey(EditorController editor, LineHandle handle, KeyEvent event) {
  if (event is KeyUpEvent) return KeyEventResult.ignored;
  final line = handle.controller;
  if (line == null || line.composing) return KeyEventResult.ignored;
  final keys = HardwareKeyboard.instance;
  final command = commandHeld;
  final shift = keys.isShiftPressed;
  final key = event.logicalKey;
  final acrossLines = editor.selection?.isCrossLine ?? false;
  KeyEventResult done(bool handled) => handled ? KeyEventResult.handled : KeyEventResult.ignored;

  // An open slash or page-link menu takes the arrows, Enter, Tab and Esc.
  if (editor.inlineMenu.value != null && !command) {
    switch (key) {
      case LogicalKeyboardKey.arrowDown:
        editor.moveMenu(1);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.arrowUp:
        editor.moveMenu(-1);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter || LogicalKeyboardKey.tab:
        return done(editor.runMenu());
      case LogicalKeyboardKey.escape:
        editor.closeMenu();
        return KeyEventResult.handled;
      // Would leave the menu open behind the focus.
      case LogicalKeyboardKey.f6:
        return KeyEventResult.handled;
    }
  }

  // Alt+↓ and Alt+↑ step through the page's review threads, on any page that has them.
  if (keys.isAltPressed && !command && !shift) {
    switch (key) {
      case LogicalKeyboardKey.arrowDown || LogicalKeyboardKey.arrowUp:
        return done(editor.stepThread(key == LogicalKeyboardKey.arrowDown ? 1 : -1));
    }
  }

  // A page that can't be edited takes moves, selection and copying; every other key that
  // would change it is swallowed, as EditableText refuses the text input itself.
  if (!editor.editable) {
    if (command && key == LogicalKeyboardKey.keyC) {
      editor.copy();
      return KeyEventResult.handled;
    }
    if (command && key == LogicalKeyboardKey.keyA) return done(editor.selectAll());
    // Ctrl+V, X, Z and the rest; within one line, EditableText's own refuse to edit.
    if (command) return done(acrossLines);
    // Nothing to indent here, so Tab leaves at once.
    if (_leaves(event)) {
      editor.leaveText(backward: shift);
      return KeyEventResult.handled;
    }
    return switch (key) {
      LogicalKeyboardKey.arrowLeft ||
      LogicalKeyboardKey.arrowRight ||
      LogicalKeyboardKey.arrowUp ||
      LogicalKeyboardKey.arrowDown => _arrow(
        editor,
        handle,
        key,
        shift: shift,
        acrossLines: acrossLines,
      ),
      LogicalKeyboardKey.enter ||
      LogicalKeyboardKey.numpadEnter ||
      LogicalKeyboardKey.backspace ||
      LogicalKeyboardKey.delete => KeyEventResult.handled,
      _ => KeyEventResult.ignored,
    };
  }

  // Esc selects the block holding the caret.
  if (key == LogicalKeyboardKey.escape && !command && !shift && !acrossLines) {
    return done(editor.selectBlock());
  }

  if (command && shift && !keys.isAltPressed) {
    switch (key) {
      case LogicalKeyboardKey.arrowUp || LogicalKeyboardKey.arrowDown:
        editor.moveBlockStep(handle.lineId, key == LogicalKeyboardKey.arrowUp ? -1 : 1);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.keyB:
        editor.toggleBlockType(handle.lineId, BlockType.quote);
        return KeyEventResult.handled;
      // The selected text made inline math, as the toolbar's button does.
      case LogicalKeyboardKey.keyM:
        if (editor.selectionToMath()) return KeyEventResult.handled;
    }
    // Ctrl+Shift+7, 8 and 9: numbered, bulleted and to-do lists.
    final list = switch (_digit(event)) {
      7 => BlockType.orderedList,
      8 => BlockType.bulletList,
      9 => BlockType.taskList,
      _ => null,
    };
    if (list != null) {
      editor.toggleBlockType(handle.lineId, list);
      return KeyEventResult.handled;
    }
  }

  // Ctrl+Alt+0 for text, 1 to 6 for headings, C for code.
  if (command && keys.isAltPressed && !shift) {
    final type = key == LogicalKeyboardKey.keyC
        ? BlockType.code
        : switch (_digit(event)) {
            0 => BlockType.text,
            final level? when level <= 6 => headingTypes[level - 1],
            _ => null,
          };
    if (type != null) {
      editor.toggleBlockType(handle.lineId, type);
      return KeyEventResult.handled;
    }
  }

  if (command && !keys.isAltPressed) {
    switch (key) {
      case LogicalKeyboardKey.keyD when !shift:
        editor.duplicate(handle.lineId);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.slash:
        final caret = editor.caretRect();
        if (caret != null) editor.openPanel(BlockMenuPanel(caret, handle.lineId));
        return KeyEventResult.handled;
      case LogicalKeyboardKey.keyZ:
        shift ? editor.redo() : editor.undo();
        return KeyEventResult.handled;
      case LogicalKeyboardKey.keyY:
        editor.redo();
        return KeyEventResult.handled;
      case LogicalKeyboardKey.keyC:
        editor.copy();
        return KeyEventResult.handled;
      case LogicalKeyboardKey.keyX:
        editor.cut();
        return KeyEventResult.handled;
      case LogicalKeyboardKey.keyV:
        editor.paste();
        return KeyEventResult.handled;
      case LogicalKeyboardKey.keyA:
        return done(editor.selectAll());
      case LogicalKeyboardKey.keyB:
        editor.toggleMark(Mark.bold);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.keyI:
        editor.toggleMark(Mark.italic);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.keyU when !shift:
        editor.toggleMark(Mark.underline);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.keyE:
        editor.toggleMark(Mark.code);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.keyS when shift:
        editor.toggleMark(Mark.strike);
        return KeyEventResult.handled;
      // A link on the selection. With none selected the key goes on to the command palette.
      case LogicalKeyboardKey.keyK when !shift && editor.selection?.isCollapsed == false:
        final rect = editor.selectionRect();
        if (rect == null) break;
        editor.openPanel(LinkPanel(rect));
        return KeyEventResult.handled;
      case LogicalKeyboardKey.backspace || LogicalKeyboardKey.delete when acrossLines:
        return done(editor.deleteSelection());
    }
    // Word moves and the like stay in the line; across lines they would act on one slice.
    return done(acrossLines);
  }

  switch (key) {
    case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
      if (shift) {
        // A line break in the line, typed over a selection across lines.
        if (acrossLines) editor.deleteSelection();
        return KeyEventResult.ignored;
      }
      if (!acrossLines && editor.document.byId(handle.lineId)?.kind == LineKind.code) {
        return KeyEventResult.ignored;
      }
      editor.splitLineAtCaret();
      return KeyEventResult.handled;
    case LogicalKeyboardKey.backspace || LogicalKeyboardKey.delete:
      if (acrossLines) return done(editor.deleteSelection());
      final selection = line.selection;
      if (!selection.isCollapsed) return KeyEventResult.ignored;
      if (key == LogicalKeyboardKey.backspace && selection.baseOffset == 0) {
        return done(editor.joinLineBackward());
      }
      if (key == LogicalKeyboardKey.delete && selection.baseOffset == line.text.length) {
        // A folded heading shows its section rather than taking in a line out of sight.
        return done(editor.unfoldAtEnd(handle.lineId) || editor.joinLineForward());
      }
      return KeyEventResult.ignored;
    case LogicalKeyboardKey.tab:
      final code = editor.document.byId(handle.lineId)?.kind == LineKind.code;
      if (code && !shift && !acrossLines) {
        editor.insertText('\t');
      } else {
        editor.indent(outward: shift);
      }
      return KeyEventResult.handled;
    case LogicalKeyboardKey.arrowLeft ||
        LogicalKeyboardKey.arrowRight ||
        LogicalKeyboardKey.arrowUp ||
        LogicalKeyboardKey.arrowDown:
      return _arrow(editor, handle, key, shift: shift, acrossLines: acrossLines);
  }
  // A character typed over a selection across lines: the selection goes first, and the
  // character then lands at the caret through the text input as usual.
  final character = event.character;
  if (acrossLines && character != null && character.isNotEmpty && character.codeUnitAt(0) >= 0x20) {
    editor.deleteSelection();
    editor.joinNextTyping();
  }
  return KeyEventResult.ignored;
}

// Keys while whole blocks are selected with Esc, which hold the focus meanwhile: Shift+↑/↓
// reach further, Backspace or Delete deletes them, Ctrl+C copies them as Markdown, Enter
// goes back to typing after them, Esc where the caret was, Tab and Shift+Tab leave the text;
// any other key back to typing.
KeyEventResult blocksKey(EditorController editor, KeyEvent event) {
  if (event is KeyUpEvent) return KeyEventResult.ignored;
  final keys = HardwareKeyboard.instance;
  // After a table's second Esc too, with nothing selected any more.
  if (editor.blocksFocus.hasPrimaryFocus && _leaves(event)) {
    editor.leaveText(backward: keys.isShiftPressed);
    return KeyEventResult.handled;
  }
  if (!editor.selectingBlocks) return KeyEventResult.ignored;
  final command = commandHeld;
  switch (event.logicalKey) {
    case LogicalKeyboardKey.arrowUp || LogicalKeyboardKey.arrowDown
        when keys.isShiftPressed && !command:
      editor.extendBlocks(event.logicalKey == LogicalKeyboardKey.arrowUp ? -1 : 1);
    case LogicalKeyboardKey.backspace || LogicalKeyboardKey.delete:
      editor.deleteBlocks();
    case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
      editor.typeAfterBlocks();
    case LogicalKeyboardKey.keyC when command:
      editor.copyBlocks();
    case final key when _modifiers.contains(key):
      return KeyEventResult.ignored;
    // To the window's next area.
    case LogicalKeyboardKey.f6:
      return KeyEventResult.ignored;
    default:
      editor.clearBlocks();
  }
  return KeyEventResult.handled;
}

// Tab, but not Ctrl+Tab, which switches tabs.
bool _leaves(KeyEvent event) =>
    event.logicalKey == LogicalKeyboardKey.tab && !HardwareKeyboard.instance.isControlPressed;

final _modifiers = {
  LogicalKeyboardKey.shiftLeft,
  LogicalKeyboardKey.shiftRight,
  LogicalKeyboardKey.controlLeft,
  LogicalKeyboardKey.controlRight,
  LogicalKeyboardKey.metaLeft,
  LogicalKeyboardKey.metaRight,
  LogicalKeyboardKey.altLeft,
  LogicalKeyboardKey.altRight,
};

const _digits = [
  LogicalKeyboardKey.digit0,
  LogicalKeyboardKey.digit1,
  LogicalKeyboardKey.digit2,
  LogicalKeyboardKey.digit3,
  LogicalKeyboardKey.digit4,
  LogicalKeyboardKey.digit5,
  LogicalKeyboardKey.digit6,
  LogicalKeyboardKey.digit7,
  LogicalKeyboardKey.digit8,
  LogicalKeyboardKey.digit9,
];

const _digitKeys = [
  PhysicalKeyboardKey.digit0,
  PhysicalKeyboardKey.digit1,
  PhysicalKeyboardKey.digit2,
  PhysicalKeyboardKey.digit3,
  PhysicalKeyboardKey.digit4,
  PhysicalKeyboardKey.digit5,
  PhysicalKeyboardKey.digit6,
  PhysicalKeyboardKey.digit7,
  PhysicalKeyboardKey.digit8,
  PhysicalKeyboardKey.digit9,
];

// The digit key pressed, 0 to 9; by its place on the keyboard when Shift or a layout
// made it another character (Shift+7 is "&" on most).
int? _digit(KeyEvent event) {
  final logical = _digits.indexOf(event.logicalKey);
  if (logical >= 0) return logical;
  final physical = _digitKeys.indexOf(event.physicalKey);
  return physical >= 0 ? physical : null;
}

KeyEventResult _arrow(
  EditorController editor,
  LineHandle handle,
  LogicalKeyboardKey key, {
  required bool shift,
  required bool acrossLines,
}) {
  final line = handle.controller!;
  final selection = line.selection;
  final id = handle.lineId;
  final step = key == LogicalKeyboardKey.arrowLeft || key == LogicalKeyboardKey.arrowUp ? -1 : 1;
  final vertical = key == LogicalKeyboardKey.arrowUp || key == LogicalKeyboardKey.arrowDown;
  // Within the line, EditableText moves the caret; at its edges the move crosses lines.
  bool withinLine(int offset) => vertical
      ? editor.hasVisualLine(id, offset, step)
      : (step < 0 ? offset > 0 : offset < line.text.length);

  if (shift) {
    if (!acrossLines && withinLine(selection.extentOffset)) {
      editor.forgetGoal();
      return KeyEventResult.ignored;
    }
    final extent = editor.selection?.extent ?? DocPosition(id, selection.extentOffset);
    final to = vertical ? editor.vertical(extent, step) : editor.stepped(extent, step);
    if (to != null) {
      if (!vertical) editor.forgetGoal();
      editor.extendTo(to);
    }
    return KeyEventResult.handled;
  }
  if (acrossLines) {
    final range = OrderedRange.of(editor.document, editor.selection!)!;
    final end = step < 0
        ? DocPosition(editor.document[range.startLine].id, range.startOffset)
        : DocPosition(editor.document[range.endLine].id, range.endOffset);
    editor.setSelection(DocSelection.collapsed(end));
    return KeyEventResult.handled;
  }
  if (!selection.isCollapsed || withinLine(selection.extentOffset)) {
    if (!vertical) editor.forgetGoal();
    return KeyEventResult.ignored;
  }
  final here = DocPosition(id, selection.extentOffset);
  final to = vertical ? editor.vertical(here, step) : editor.stepped(here, step);
  if (to == null) return KeyEventResult.ignored;
  editor.moveCaret(to);
  return KeyEventResult.handled;
}
