// Spell checking an editor's lines (docs/agent/phase8-native-ui-plan.md, Spell check): only
// the rows that are built (the lines in view) and the lines edited, a pause after the last
// keystroke, one batch per call off the UI thread. A result redraws only its own line, and
// only when its underlines changed. The word being typed isn't flagged until the caret
// leaves it.
import 'dart:async';

import 'package:flutter/widgets.dart';

import '../../rust/api/app.dart';
import '../../rust/api/spell.dart';
import '../editor_controller.dart';
import '../model/line.dart';
import 'speller.dart';

// Typing checks once it pauses; rows coming into view almost at once, a scroll's worth
// together.
const _typingQuiet = Duration(milliseconds: 400);
const _viewQuiet = Duration(milliseconds: 50);

// Marks whose text is never checked: inline code and links.
const _unchecked = {'code', 'link'};

@immutable
class _Checked {
  const _Checked(this.text, this.ranges);

  final String text;
  final List<TextRange> ranges;
}

class SpellLines {
  SpellLines(this._editor, this._source) {
    _source.speller.addListener(_spellerChanged);
    _editor.selectionNotifier.addListener(_caretMoved);
  }

  final EditorController _editor;
  final SpellSource _source;
  final _due = <int>{};
  // Each checked line's text and misspelled words, kept while the page is open so a row
  // scrolled back into view shows them without asking again.
  final _results = <int, _Checked>{};
  Timer? _soon;
  var _running = false;
  var _disposed = false;
  // The line typed in last, whose word at the caret waits.
  int? _typing;

  Speller? get _speller => _source.speller.value;

  // A row was built: its line's last result shows, or it is checked soon.
  void mounted(int id) {
    final result = _results[id];
    if (result != null && result.text == _editor.document.byId(id)?.text) {
      _show(id);
      return;
    }
    _due.add(id);
    _soon ??= Timer(_viewQuiet, _run);
  }

  // A line's text changed: checked once typing pauses.
  void edited(int id) {
    _typing = id;
    _due.add(id);
    _soon?.cancel();
    _soon = Timer(_typingQuiet, _run);
  }

  // What to send for line `id`: a built paragraph or heading with text, less its code and
  // links; null for anything else.
  SpellLine? _request(int id) {
    final line = _editor.document.byId(id);
    if (line == null || _editor.handleOf(id)?.controller == null) return null;
    if (line.kind != LineKind.paragraph && line.kind != LineKind.heading) return null;
    if (line.text.trim().isEmpty) return null;
    final skip = <SpellRange>[];
    var at = 0;
    for (final run in line.inline.runs) {
      final end = at + run.text.length;
      if (run.marks.any((mark) => _unchecked.contains(mark.type))) {
        skip.add(SpellRange(start: at, end: end));
      }
      at = end;
    }
    return SpellLine(id: id, text: line.text, skip: skip);
  }

  Future<void> _run() async {
    _soon = null;
    final speller = _speller;
    // A run in flight starts the next itself.
    if (_running || speller == null || _disposed) return;
    final lines = [for (final id in _due) ?_request(id)];
    _due.clear();
    if (lines.isEmpty) return;
    _running = true;
    try {
      final found = await speller.check(lines);
      if (_disposed || !identical(speller, _speller)) return;
      final texts = {for (final line in lines) line.id: line.text};
      for (final line in found) {
        final text = texts[line.id];
        if (text == null) continue;
        _results[line.id] = _Checked(text, [
          for (final range in line.ranges) TextRange(start: range.start, end: range.end),
        ]);
        _show(line.id);
      }
    } on Object catch (error) {
      // Nothing to act on: the lines keep their underlines until the next check.
      debugPrint('Couldn’t check spelling: ${error is BridgeError ? error.message : error}');
    } finally {
      _running = false;
      if (_due.isNotEmpty && !_disposed) _soon ??= Timer(_viewQuiet, _run);
    }
  }

  void _show(int id) {
    final controller = _editor.handleOf(id)?.controller;
    final result = _results[id];
    if (controller == null || result == null) return;
    controller.showMisspellings(result.text, _shown(id, result));
  }

  // The result less the word the caret ends while it is being typed.
  List<TextRange> _shown(int id, _Checked result) {
    final at = _editor.selection;
    if (_typing != id || at == null || !at.isCollapsed || at.extent.line != id) {
      return result.ranges;
    }
    return [
      for (final range in result.ranges)
        if (range.end != at.extent.offset) range,
    ];
  }

  // The caret moved: a word held back while typed shows once the caret leaves it.
  void _caretMoved() {
    final typing = _typing;
    if (typing == null) return;
    final at = _editor.selection;
    if (at == null || at.extent.line != typing) _typing = null;
    _show(typing);
  }

  // Checking turned off, or another language: every underline goes, and the lines in view
  // are checked again with the new checker.
  void _spellerChanged() {
    _results.clear();
    _due.clear();
    _soon?.cancel();
    _soon = null;
    final on = _speller != null;
    for (final id in _editor.mountedLines) {
      _editor.handleOf(id)?.controller?.showMisspellings('', const []);
      if (on) _due.add(id);
    }
    if (_due.isNotEmpty) _soon = Timer(_viewQuiet, _run);
  }

  // Likelier words for `word`; none when checking is off or the checker fails.
  Future<List<String>> suggest(String word) async {
    final speller = _speller;
    if (speller == null) return const [];
    try {
      return await speller.suggest(word);
    } on Object catch (error) {
      debugPrint('Couldn’t find suggestions: ${error is BridgeError ? error.message : error}');
      return const [];
    }
  }

  // Into the personal dictionary: its underlines go at once; a failure is told.
  Future<void> add(String word) async {
    final speller = _speller;
    if (speller == null) return;
    _forget(word, anyCase: word == word.toLowerCase());
    try {
      await speller.add(word);
    } on Object catch (error) {
      final why = error is BridgeError ? ' ${error.message}' : '';
      _source.failed('Couldn’t add “$word” to your dictionary.$why');
    }
  }

  void ignore(String word) {
    _speller?.ignore(word);
    _forget(word, anyCase: false);
  }

  // Drops `word`'s underlines from every line checked (in any case when `anyCase`, as a word
  // added in lower case passes capitalised too).
  void _forget(String word, {required bool anyCase}) {
    bool same(String other) => other == word || (anyCase && other.toLowerCase() == word);
    for (final MapEntry(key: id, value: result) in _results.entries.toList()) {
      final kept = [
        for (final range in result.ranges)
          if (!same(range.textInside(result.text))) range,
      ];
      if (kept.length == result.ranges.length) continue;
      _results[id] = _Checked(result.text, kept);
      _show(id);
    }
  }

  void dispose() {
    _disposed = true;
    _soon?.cancel();
    _source.speller.removeListener(_spellerChanged);
    _editor.selectionNotifier.removeListener(_caretMoved);
  }
}
