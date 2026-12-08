// Spell checking (docs/agent/phase8-native-ui-plan.md, Spell check). Desktop checks with a
// Hunspell dictionary in Rust: the system's, one in the app's `dictionaries` folder, or the
// en_US one built in. Phones keep their platform's own spell checker, with the same word
// rules and personal dictionary in Rust. Nothing is ever downloaded.
import 'dart:io';
import 'dart:ui';

import 'package:flutter/services.dart';

import '../editor/spell/speller.dart';
import '../rust/api/spell.dart';

abstract interface class SpellCalls {
  // The languages with a dictionary, and the one the system's language picks; null on a
  // phone, whose own spell checker follows its keyboard.
  Future<SpellLanguages?> languages();

  // A checker for `language`, null for the system's; throws a BridgeError in words.
  Future<Speller> open(String? language);
}

bool get _phone => Platform.isAndroid || Platform.isIOS;

class RustSpellCalls implements SpellCalls {
  RustSpellCalls(this._dataDir);

  final String _dataDir;

  String? get _home => Platform.environment['HOME'];

  @override
  Future<SpellLanguages?> languages() async {
    if (_phone) return null;
    return spellLanguages(dataDir: _dataDir, home: _home, locale: Platform.localeName);
  }

  @override
  Future<Speller> open(String? language) async {
    if (_phone) return _PlatformSpeller(await SpellChecker.platform(dataDir: _dataDir));
    final chosen = language ?? (await languages())!.system;
    return _RustSpeller(await SpellChecker.open(dataDir: _dataDir, home: _home, language: chosen));
  }
}

class _RustSpeller implements Speller {
  _RustSpeller(this._checker);

  final SpellChecker _checker;

  @override
  Future<List<LineMisspellings>> check(List<SpellLine> lines) => _checker.checkLines(lines: lines);

  @override
  Future<List<String>> suggest(String word) => _checker.suggest(word: word);

  @override
  Future<void> add(String word) => _checker.addWord(word: word);

  @override
  void ignore(String word) => _checker.ignoreWord(word: word);
}

// Suggestions the platform gave are kept for the menu, up to this many words.
const _keptSuggestions = 500;

// The phone's own spell checker flags words; Rust keeps those worth flagging and not in
// the personal dictionary.
class _PlatformSpeller implements Speller {
  _PlatformSpeller(this._checker);

  final SpellChecker _checker;
  final SpellCheckService _service = DefaultSpellCheckService();
  final _suggestions = <String, List<String>>{};

  @override
  Future<List<LineMisspellings>> check(List<SpellLine> lines) async {
    final locale = PlatformDispatcher.instance.locale;
    final asked = <SpellLine>[];
    for (final line in lines) {
      final spans = await _service.fetchSpellCheckSuggestions(locale, line.text) ?? const [];
      if (_suggestions.length > _keptSuggestions) _suggestions.clear();
      for (final span in spans) {
        _suggestions[span.range.textInside(line.text)] = span.suggestions;
      }
      asked.add(
        SpellLine(
          id: line.id,
          text: line.text,
          skip: line.skip,
          flagged: [
            for (final span in spans) SpellRange(start: span.range.start, end: span.range.end),
          ],
        ),
      );
    }
    return _checker.checkLines(lines: asked);
  }

  @override
  Future<List<String>> suggest(String word) async => _suggestions[word] ?? const [];

  @override
  Future<void> add(String word) => _checker.addWord(word: word);

  @override
  void ignore(String word) => _checker.ignoreWord(word: word);
}
