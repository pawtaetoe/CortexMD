// Settings → Spelling: whether to check spelling and in which language (the system's
// unless chosen), kept on the device; and the checker open for them, which the editor
// checks with. Words ignored are kept on the device per vault, never in it.
import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../core/device_store.dart';
import '../core/spell_calls.dart';
import '../editor/spell/speller.dart';
import '../rust/api/spell.dart';

const _onKey = 'spell-check';
const _languageKey = 'spell-language';
// Followed by the vault's root: the words Ignore was picked for there.
const _ignoredKey = 'spell-ignored';

class Spelling implements SpellSource {
  Spelling(this._calls, this._store)
    : enabled = ValueNotifier(_store.read(_onKey) != false),
      language = ValueNotifier(switch (_store.read(_languageKey)) {
        final String chosen => chosen,
        _ => null,
      });

  final SpellCalls _calls;
  final DeviceStore _store;
  final ValueNotifier<bool> enabled;
  // Null follows the system's language.
  final ValueNotifier<String?> language;
  // The dictionaries on this device; null on a phone, or until they are listed.
  final languages = ValueNotifier<SpellLanguages?>(null);
  // Why the dictionaries couldn't be listed, in words for Settings.
  final listProblem = ValueNotifier<String?>(null);
  // Why spelling isn't being checked when it is on, in words for Settings.
  final problem = ValueNotifier<String?>(null);
  // Told of a failure while editing (a word that couldn't be added).
  void Function(String words)? onFailure;
  var _opening = 0;
  final _ignored = <String>{};
  var _ignoredAt = '$_ignoredKey:';

  @override
  final ValueNotifier<Speller?> speller = ValueNotifier(null);

  @override
  void failed(String words) => onFailure?.call(words);

  // Reads the words ignored in the vault at `root`; the checker stops flagging them.
  void loadIgnored(String? root) {
    _ignoredAt = '$_ignoredKey:${root ?? ''}';
    _ignored
      ..clear()
      ..addAll([
        if (_store.read(_ignoredAt) case final List<Object?> words)
          for (final word in words)
            if (word is String) word,
      ]);
    final open = speller.value;
    if (open != null) _ignoreAll(open);
  }

  @override
  void ignore(String word) {
    speller.value?.ignore(word);
    if (_ignored.add(word)) _store.write(_ignoredAt, [..._ignored]);
  }

  void _ignoreAll(Speller open) {
    for (final word in _ignored) {
      open.ignore(word);
    }
  }

  // Lists the dictionaries, then opens the checker if spelling is on.
  Future<void> start() async {
    await listLanguages();
    await _open();
  }

  // Lists the dictionaries; a failure is kept apart from the checker's own.
  Future<void> listLanguages() async {
    listProblem.value = null;
    try {
      languages.value = await _calls.languages();
    } on Object catch (error) {
      listProblem.value = 'Couldn’t list the dictionaries. ${failureWords(error)}';
    }
  }

  void setEnabled(bool on) {
    enabled.value = on;
    _store.write(_onKey, on);
    _open();
  }

  // `chosen` null follows the system's language.
  void setLanguage(String? chosen) {
    language.value = chosen;
    _store.write(_languageKey, chosen);
    _open();
  }

  // The checker for the settings now; the last one stays until it is ready, and a newer
  // choice wins over one still opening.
  Future<void> _open() async {
    final opening = ++_opening;
    problem.value = null;
    if (!enabled.value) {
      speller.value = null;
      return;
    }
    try {
      final opened = await _calls.open(language.value);
      if (opening != _opening) return;
      _ignoreAll(opened);
      speller.value = opened;
    } on Object catch (error) {
      if (opening != _opening) return;
      speller.value = null;
      problem.value = 'Couldn’t open the dictionary. ${failureWords(error)}';
    }
  }

  void dispose() {
    _opening++;
    for (final ChangeNotifier notifier in [
      enabled,
      language,
      languages,
      listProblem,
      problem,
      speller,
    ]) {
      notifier.dispose();
    }
  }
}
