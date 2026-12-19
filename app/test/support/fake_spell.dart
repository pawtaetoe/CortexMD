// Spell checking for widget tests: words in `misspelled` are flagged wherever they stand as
// whole words outside the skipped ranges, and each has the suggestions given.
import 'dart:async';

import 'package:cortexmd/src/core/spell_calls.dart';
import 'package:cortexmd/src/editor/spell/speller.dart';
import 'package:cortexmd/src/rust/api/spell.dart';

class FakeSpellCalls implements SpellCalls {
  FakeSpellCalls({Map<String, List<String>>? misspelled})
    : speller = FakeSpeller(
        misspelled ??
            const {
              'teh': ['the', 'ten'],
              'wrod': ['word'],
            },
      );

  final FakeSpeller speller;
  final opened = <String?>[];
  // Thrown by the next listing of the dictionaries, then cleared.
  Object? languagesFailure;

  @override
  Future<SpellLanguages?> languages() async {
    if (languagesFailure case final failure?) {
      languagesFailure = null;
      throw failure;
    }
    return const SpellLanguages(available: ['en_GB', 'en_US'], system: 'en_US');
  }

  @override
  Future<Speller> open(String? language) async {
    opened.add(language);
    return speller;
  }
}

class FakeSpeller implements Speller {
  FakeSpeller(Map<String, List<String>> misspelled) : _misspelled = {...misspelled};

  final Map<String, List<String>> _misspelled;
  final added = <String>[];
  final ignored = <String>[];
  // Lines checked per call.
  final checks = <List<SpellLine>>[];
  // Holds checks until completed, to see what shows before a result.
  Completer<void>? gate;

  @override
  Future<List<LineMisspellings>> check(List<SpellLine> lines) async {
    checks.add(lines);
    await gate?.future;
    return [for (final line in lines) LineMisspellings(id: line.id, ranges: _found(line))];
  }

  List<SpellRange> _found(SpellLine line) => [
    for (final match in RegExp(r"[\p{L}']+", unicode: true).allMatches(line.text))
      if (_misspelled.containsKey(match[0]) &&
          !line.skip.any((skip) => skip.start < match.end && match.start < skip.end))
        SpellRange(start: match.start, end: match.end),
  ];

  @override
  Future<List<String>> suggest(String word) async => _misspelled[word] ?? const [];

  @override
  Future<void> add(String word) async {
    added.add(word);
    _misspelled.remove(word);
  }

  @override
  void ignore(String word) {
    ignored.add(word);
    _misspelled.remove(word);
  }
}
