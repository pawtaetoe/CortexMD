// Settings → Appearance (docs/03 §4): the theme, the notes' width, and their font and text
// size for pages that don't choose their own, kept on the device.
import 'package:flutter/foundation.dart';

import '../core/device_store.dart';

enum ThemeChoice { system, light, dark }

enum NoteFont { sans, serif, mono }

// The notes' text size: S 15 px, M 16 px (the default), L 18 px.
enum TextSize {
  small(15),
  medium(16),
  large(18);

  const TextSize(this.pixels);

  final double pixels;
}

// How wide notes are, for every note: Small 45 rem, Medium 54 rem (the default), Large 66 rem.
enum PageWidth {
  small(720),
  medium(864),
  large(1056);

  const PageWidth(this.pixels);

  final double pixels;
}

const _themeKey = 'theme';
const _fontKey = 'note-font';
const _sizeKey = 'note-size';
const _widthKey = 'note-width';

T _named<T extends Enum>(List<T> values, Object? name, T fallback) =>
    values.where((value) => value.name == name).firstOrNull ?? fallback;

class Appearance {
  Appearance(this._store)
    : theme = ValueNotifier(_named(ThemeChoice.values, _store.read(_themeKey), ThemeChoice.system)),
      font = ValueNotifier(_named(NoteFont.values, _store.read(_fontKey), NoteFont.sans)),
      size = ValueNotifier(_named(TextSize.values, _store.read(_sizeKey), TextSize.medium)),
      width = ValueNotifier(_named(PageWidth.values, _store.read(_widthKey), PageWidth.medium));

  final DeviceStore _store;
  final ValueNotifier<ThemeChoice> theme;
  // The font and text size of pages that don't choose their own.
  final ValueNotifier<NoteFont> font;
  final ValueNotifier<TextSize> size;
  final ValueNotifier<PageWidth> width;

  void setTheme(ThemeChoice choice) {
    theme.value = choice;
    _store.write(_themeKey, choice.name);
  }

  void setFont(NoteFont choice) {
    font.value = choice;
    _store.write(_fontKey, choice.name);
  }

  void setSize(TextSize choice) {
    size.value = choice;
    _store.write(_sizeKey, choice.name);
  }

  void setWidth(PageWidth choice) {
    width.value = choice;
    _store.write(_widthKey, choice.name);
  }
}
