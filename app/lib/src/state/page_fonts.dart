// A page's own font and text size, chosen in its ⋯ menu (docs/03 §4, Font and Text Size):
// kept per vault on the device like the React app's `cortexmd.pageFonts`, so the page's file
// never changes for them. Choosing the default again drops the choice.
import '../core/device_store.dart';
import 'appearance.dart';
import 'kept_per_page.dart';

// What a page chose; null for what follows Settings.
typedef PageFont = ({NoteFont? font, TextSize? size});

const PageFont noPageFont = (font: null, size: null);

T? _named<T extends Enum>(List<T> values, Object? name) =>
    values.where((value) => value.name == name).firstOrNull;

class PageFonts extends KeptPerPage<PageFont> {
  PageFonts(DeviceStore store, this._appearance)
    : super(
        store,
        'page-fonts',
        none: noPageFont,
        encode: (font) => {'font': ?font.font?.name, 'size': ?font.size?.name},
        decode: (kept) => kept is Map
            ? (
                font: _named(NoteFont.values, kept['font']),
                size: _named(TextSize.values, kept['size']),
              )
            : null,
      );

  final Appearance _appearance;

  // The font the page at `path` shows in: its own, else Settings'.
  NoteFont fontOf(String path) => of(path).value.font ?? _appearance.font.value;

  TextSize sizeOf(String path) => of(path).value.size ?? _appearance.size.value;

  void chooseFont(String path, NoteFont font) =>
      set(path, (font: font == _appearance.font.value ? null : font, size: of(path).value.size));

  void chooseSize(String path, TextSize size) =>
      set(path, (font: of(path).value.font, size: size == _appearance.size.value ? null : size));
}
