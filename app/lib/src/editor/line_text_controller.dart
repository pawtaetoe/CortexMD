// One line's text in its EditableText. The text and marks shown are the model's line;
// while an input method composes, the composing text shows over it (underlined) without
// becoming an edit until it is committed, so the model, undo and saves never hold it.
import 'package:flutter/widgets.dart';

import 'model/inline.dart';

// Told of each change EditableText makes: `before` is the value it replaced.
typedef LineChanged = void Function(LineTextController line, TextEditingValue before);

// How a mark and an inline atom look, from the editor's theme.
abstract interface class InlineLook {
  TextStyle markStyle(BuildContext context, List<Mark> marks);

  // `lineId` and `offset` say where an atom in a line stands, for clicks on it to act there.
  InlineSpan atom(BuildContext context, InlineRun atom, TextStyle style, {int? lineId, int offset});
}

class LineTextController extends TextEditingController {
  LineTextController({
    required this.lineId,
    required Inline inline,
    required this.look,
    required this.onChanged,
    TextSelection? selection,
  }) : _committed = inline,
       super.fromValue(
         TextEditingValue(
           text: inline.text,
           selection: selection ?? const TextSelection.collapsed(offset: -1),
         ),
       );

  final int lineId;
  final InlineLook look;
  final LineChanged onChanged;
  Inline _committed;
  bool _quiet = false;
  // The composing view: the text it was built for, and the runs.
  (String, Inline)? _shown;

  // The line as the model holds it.
  Inline get committed => _committed;

  // Whether an input method is composing in this line now.
  bool get composing => value.composing.isValid && !value.composing.isCollapsed;

  @override
  set value(TextEditingValue next) {
    if (_quiet) {
      super.value = next;
      return;
    }
    final before = value;
    super.value = next;
    if (before != next) onChanged(this, before);
  }

  // Shows the model's `inline` and `selection`, as the editor changed them, without
  // reporting it back as an edit.
  void show(Inline inline, TextSelection selection) {
    final restyled = inline != _committed;
    _committed = inline;
    _shown = null;
    _quietly(TextEditingValue(text: inline.text, selection: selection));
    if (restyled && text == inline.text) notifyListeners();
  }

  // Takes `inline`, which the typing that EditableText already shows produced.
  void commit(Inline inline) {
    _committed = inline;
    _shown = null;
  }

  // Draws the text again with the same runs, as how a mark looks changed (a thread hovered).
  void restyle() => notifyListeners();

  void showSelection(TextSelection selection) {
    if (selection == value.selection) return;
    _quietly(value.copyWith(selection: selection));
  }

  // Shows `next` as is, keeping its composing range, without reporting it as an edit.
  void showValue(TextEditingValue next) => _quietly(next);

  void _quietly(TextEditingValue next) {
    _quiet = true;
    try {
      value = next;
    } finally {
      _quiet = false;
    }
  }

  // The runs to draw: the model's, with the text changed since in place while composing.
  Inline _display() {
    final now = text;
    if (now == _committed.text) return _committed;
    final cached = _shown;
    if (cached != null && cached.$1 == now) return cached.$2;
    final old = _committed.text;
    var prefix = 0;
    final shortest = old.length < now.length ? old.length : now.length;
    while (prefix < shortest && old.codeUnitAt(prefix) == now.codeUnitAt(prefix)) {
      prefix++;
    }
    var suffix = 0;
    while (suffix < shortest - prefix &&
        old.codeUnitAt(old.length - 1 - suffix) == now.codeUnitAt(now.length - 1 - suffix)) {
      suffix++;
    }
    final shown = _committed.replace(
      prefix,
      old.length - suffix,
      now.substring(prefix, now.length - suffix),
      _committed.marksAt(prefix),
    );
    _shown = (now, shown);
    return shown;
  }

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    final inline = _display();
    final composingRange = withComposing && composing ? value.composing : TextRange.empty;
    final children = <InlineSpan>[];
    var at = 0;
    for (final run in inline.runs) {
      final end = at + run.text.length;
      final runStyle = run.marks.isEmpty ? null : look.markStyle(context, run.marks);
      if (run.atom != null && run.text == atomChar) {
        children.add(
          look.atom(
            context,
            run,
            (style ?? const TextStyle()).merge(runStyle),
            lineId: lineId,
            offset: at,
          ),
        );
      } else {
        _addText(children, run.text, at, runStyle, composingRange);
      }
      at = end;
    }
    return TextSpan(style: style, children: children);
  }

  // `text` at `start`, with the composing part underlined.
  static void _addText(
    List<InlineSpan> out,
    String text,
    int start,
    TextStyle? style,
    TextRange composing,
  ) {
    final end = start + text.length;
    if (!composing.isValid || composing.end <= start || composing.start >= end) {
      out.add(TextSpan(text: text, style: style));
      return;
    }
    final from = (composing.start - start).clamp(0, text.length);
    final to = (composing.end - start).clamp(0, text.length);
    const underline = TextStyle(decoration: TextDecoration.underline);
    if (from > 0) out.add(TextSpan(text: text.substring(0, from), style: style));
    out.add(TextSpan(text: text.substring(from, to), style: style?.merge(underline) ?? underline));
    if (to < text.length) out.add(TextSpan(text: text.substring(to), style: style));
  }
}
