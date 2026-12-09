// What the editor checks spelling with: a desktop's Hunspell dictionary in Rust, or a
// phone's own spell checker (core/spell_calls.dart). Every call runs off the UI thread.
import 'package:flutter/foundation.dart';

import '../../rust/api/spell.dart';

abstract interface class Speller {
  // Each line's misspelled words, UTF-16 ranges in its text.
  Future<List<LineMisspellings>> check(List<SpellLine> lines);

  // Likelier words for `word`, best first.
  Future<List<String>> suggest(String word);

  // Into the personal dictionary; throws a BridgeError in words when it can't be written.
  Future<void> add(String word);

  // Not flagged again by this checker.
  void ignore(String word);
}

// The checker spelling is on with (null while it is off or still opening), and where a
// failure the user should hear of goes.
abstract interface class SpellSource {
  ValueListenable<Speller?> get speller;

  void failed(String words);

  // Not flagged again in this vault on this device, by any checker opened later too.
  void ignore(String word);
}
