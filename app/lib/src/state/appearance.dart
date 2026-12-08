// Settings → Appearance (docs/03 §4): the theme and the notes' font, kept on the device.
import 'package:flutter/foundation.dart';

import '../core/device_store.dart';

enum ThemeChoice { system, light, dark }

enum NoteFont { sans, serif, mono }

const _themeKey = 'theme';
const _fontKey = 'note-font';

T _named<T extends Enum>(List<T> values, Object? name, T fallback) =>
    values.where((value) => value.name == name).firstOrNull ?? fallback;

class Appearance {
  Appearance(this._store)
    : theme = ValueNotifier(_named(ThemeChoice.values, _store.read(_themeKey), ThemeChoice.system)),
      font = ValueNotifier(_named(NoteFont.values, _store.read(_fontKey), NoteFont.sans));

  final DeviceStore _store;
  final ValueNotifier<ThemeChoice> theme;
  final ValueNotifier<NoteFont> font;

  void setTheme(ThemeChoice choice) {
    theme.value = choice;
    _store.write(_themeKey, choice.name);
  }

  void setFont(NoteFont choice) {
    font.value = choice;
    _store.write(_fontKey, choice.name);
  }
}
