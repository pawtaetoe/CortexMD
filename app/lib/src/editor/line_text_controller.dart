// One line's text in its EditableText. The text and marks shown are the model's line;
// while an input method composes, the composing text shows over it (underlined) without
// becoming an edit until it is committed, so the model, undo and saves never hold it.
// Misspelled words carry a wavy underline, kept in place as the text around them changes.
import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import 'model/inline.dart';

// Told of each change EditableText makes: `before` is the value it replaced.
typedef LineChanged = void Function(LineTextController line, TextEditingValue before);

// How a mark and an inline atom look, from the editor's theme.
abstract interface class InlineLook {
  TextStyle markStyle(BuildContext context, List<Mark> marks);

  // As `markStyle`, for the runs of `line`: the words a suggestion replaces there are struck.
  TextStyle Function(List<Mark> marks) lineStyles(BuildContext context, Inline line);

  // `lineId` and `offset` say where an atom in a line stands, for clicks on it to act there.
  InlineSpan atom(BuildContext context, InlineRun atom, TextStyle style, {int? lineId, int offset});

  // A misspelled word's underline.
  TextStyle misspelled(BuildContext context);
}

class LineTextController extends TextEditingController {
  LineTextController({
    required this.lineId,
    required Inline inline,
    required this.look,
    required this.onChanged,
    TextSelection? selection,
  }) : _committed = ValueNotifier(inline),
       super.fromValue(
         TextEditingValue(
           text: inline.text,
           selection: selection ?? const TextSelection.collapsed(offset: -1),
         ),
       );

  final int lineId;
  final InlineLook look;
  final LineChanged onChanged;
  final ValueNotifier<Inline> _committed;
  bool _quiet = false;
  // The composing view: the text it was built for, and the runs.
  (String, Inline)? _shown;
  // Misspelled words as checked in `_spellText`, and as they stand in the text now.
  String _spellText = '';
  List<TextRange> _misspelled = const [];
  (String, List<TextRange>)? _movedMisspelled;

  // The line as the model holds it.
  Inline get committed => _committed.value;

  // Told once `committed` changes, which for typing is after this line's own listeners.
  ValueListenable<Inline> get commits => _committed;

  // The runs as drawn, composing text included.
  Inline get shown => _display();

  // Underlines `ranges`, the misspelled words of `checked`; told again with the same, it
  // draws nothing new.
  void showMisspellings(String checked, List<TextRange> ranges) {
    if (checked == _spellText && listEquals(ranges, _misspelled)) return;
    final shownBefore = _misspellings();
    _spellText = checked;
    _misspelled = ranges;
    _movedMisspelled = null;
    if (!listEquals(shownBefore, _misspellings())) notifyListeners();
  }

  // The misspelled word at `offset` (a character's, or the caret's just after it).
  TextRange? misspellingAt(int offset) {
    for (final range in _misspellings()) {
      if (range.start <= offset && offset <= range.end) return range;
    }
    return null;
  }

  // The words as checked, moved with the text typed since: those before the change stay,
  // those after it shift, and any it touched go until the next check.
  List<TextRange> _misspellings() {
    final now = text;
    if (now == _spellText || _misspelled.isEmpty) return now == _spellText ? _misspelled : const [];
    final cached = _movedMisspelled;
    if (cached != null && cached.$1 == now) return cached.$2;
    final old = _spellText;
    final (prefix, suffix) = _sameEnds(old, now);
    final shift = now.length - old.length;
    final moved = [
      for (final range in _misspelled)
        if (range.end < prefix)
          range
        else if (range.start > old.length - suffix)
          TextRange(start: range.start + shift, end: range.end + shift),
    ];
    _movedMisspelled = (now, moved);
    return moved;
  }

  // How many code units `old` and `now` share at their starts, then at their ends.
  static (int, int) _sameEnds(String old, String now) {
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
    return (prefix, suffix);
  }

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
    if (before == next) return;
    // An error escaping here would leave EditableText's batch edit open, and the platform
    // would never hear this line's text again; it is reported instead.
    try {
      onChanged(this, before);
    } catch (error, stack) {
      FlutterError.reportError(
        FlutterErrorDetails(
          exception: error,
          stack: stack,
          library: 'editor',
          context: ErrorDescription('while applying an edit to a line'),
        ),
      );
    }
  }

  // Shows the model's `inline` and `selection`, as the editor changed them, without
  // reporting it back as an edit.
  void show(Inline inline, TextSelection selection) {
    final restyled = inline != committed;
    _committed.value = inline;
    _shown = null;
    _quietly(TextEditingValue(text: inline.text, selection: selection));
    if (restyled && text == inline.text) notifyListeners();
  }

  // Takes `inline`, which the typing that EditableText already shows produced.
  void commit(Inline inline) {
    _committed.value = inline;
    _shown = null;
  }

  @override
  void dispose() {
    _committed.dispose();
    super.dispose();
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
    if (now == committed.text) return committed;
    final cached = _shown;
    if (cached != null && cached.$1 == now) return cached.$2;
    final old = committed.text;
    final (prefix, suffix) = _sameEnds(old, now);
    final shown = committed.replace(
      prefix,
      old.length - suffix,
      now.substring(prefix, now.length - suffix),
      committed.marksAt(prefix),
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
    final styleOf = look.lineStyles(context, committed);
    final composingRange = withComposing && composing ? value.composing : TextRange.empty;
    final misspelled = _misspellings();
    final wavy = misspelled.isEmpty ? null : look.misspelled(context);
    final children = <InlineSpan>[];
    var at = 0;
    for (final run in inline.runs) {
      final end = at + run.text.length;
      final runStyle = run.marks.isEmpty ? null : styleOf(run.marks);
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
        _addText(
          children,
          run.text,
          at,
          runStyle,
          composingRange,
          misspelled,
          wavy == null ? null : _withDecorations(wavy, [style?.decoration, runStyle?.decoration]),
        );
      }
      at = end;
    }
    return TextSpan(style: style, children: children);
  }

  // The underline as well as a line's or mark's own decoration (a done task's strike).
  static TextStyle _withDecorations(TextStyle wavy, List<TextDecoration?> own) =>
      wavy.copyWith(decoration: TextDecoration.combine([...own.nonNulls, wavy.decoration!]));

  // `text` at `start`, with the composing part underlined and misspelled words in `wavy`;
  // the composing underline wins where they meet.
  static void _addText(
    List<InlineSpan> out,
    String text,
    int start,
    TextStyle? style,
    TextRange composing,
    List<TextRange> misspelled,
    TextStyle? wavy,
  ) {
    final end = start + text.length;
    bool touches(TextRange range) => range.isValid && range.end > start && range.start < end;
    final cuts = <int>{start, end};
    var touched = false;
    for (final range in [composing, ...misspelled]) {
      if (!touches(range)) continue;
      touched = true;
      cuts
        ..add(range.start.clamp(start, end))
        ..add(range.end.clamp(start, end));
    }
    if (!touched) {
      out.add(TextSpan(text: text, style: style));
      return;
    }
    const underline = TextStyle(decoration: TextDecoration.underline);
    final points = cuts.toList()..sort();
    for (var at = 0; at < points.length - 1; at++) {
      final (from, to) = (points[at], points[at + 1]);
      bool covers(TextRange range) => range.isValid && range.start <= from && to <= range.end;
      final extra = covers(composing) ? underline : (misspelled.any(covers) ? wavy : null);
      out.add(
        TextSpan(
          text: text.substring(from - start, to - start),
          style: extra == null ? style : (style?.merge(extra) ?? extra),
        ),
      );
    }
  }
}
