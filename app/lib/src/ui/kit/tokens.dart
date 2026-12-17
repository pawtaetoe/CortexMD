// The app's look, from the React app's Tailwind classes (src/styles.css, src/sidebar,
// src/tabs): warm stone neutrals, one indigo accent, 6-10 px radii, hairline borders.
import 'package:flutter/widgets.dart';

import '../layout.dart';

// Tailwind's stone, indigo and status colours the React app uses.
abstract final class Hue {
  static const stone50 = Color(0xFFFAFAF9);
  static const stone100 = Color(0xFFF5F5F4);
  static const stone200 = Color(0xFFE7E5E4);
  static const stone300 = Color(0xFFD6D3D1);
  static const stone400 = Color(0xFFA8A29E);
  static const stone500 = Color(0xFF78716C);
  static const stone600 = Color(0xFF57534E);
  static const stone700 = Color(0xFF44403C);
  static const stone800 = Color(0xFF292524);
  static const stone900 = Color(0xFF1C1917);
  static const stone950 = Color(0xFF0C0A09);
  static const indigo200 = Color(0xFFC7D2FE);
  static const indigo300 = Color(0xFFA5B4FC);
  static const indigo400 = Color(0xFF818CF8);
  static const indigo500 = Color(0xFF6366F1);
  static const indigo600 = Color(0xFF4F46E5);
  static const indigo700 = Color(0xFF4338CA);
  static const indigo900 = Color(0xFF312E81);
  static const emerald600 = Color(0xFF059669);
  static const amber400 = Color(0xFFFBBF24);
  static const amber600 = Color(0xFFD97706);
  static const amber700 = Color(0xFFB45309);
  static const rose600 = Color(0xFFE11D48);
  static const red600 = Color(0xFFDC2626);
  static const red700 = Color(0xFFB91C1C);
  static const emerald500 = Color(0xFF10B981);
  static const red300 = Color(0xFFFCA5A5);
}

// The colours each surface takes, light or dark.
@immutable
class Palette {
  const Palette({
    required this.page,
    required this.sidebar,
    required this.raised,
    required this.hover,
    required this.selected,
    required this.border,
    required this.fieldLine,
    required this.text,
    required this.muted,
    required this.faint,
    required this.accent,
    required this.accentText,
    required this.focus,
    required this.link,
    required this.linkLine,
    required this.codeFill,
    required this.quoteRail,
    required this.backdrop,
    required this.error,
    required this.ok,
    required this.attention,
  });

  // A filled button's colours, white text on them at 4.5:1 or more.
  Color get accentFill => Hue.indigo600;
  Color get accentHover => Hue.indigo700;
  Color get errorFill => Hue.red600;
  Color get errorHover => Hue.red700;
  Color get onAccent => const Color(0xFFFFFFFF);

  final Color page;
  final Color sidebar;
  final Color raised;
  final Color hover;
  final Color selected;
  final Color border;
  // A text field's outline, a step darker than `border` so a field shows beside its fill.
  final Color fieldLine;
  final Color text;
  final Color muted;
  final Color faint;
  final Color accent;
  // The accent as text on the page, at 4.5:1 or more.
  final Color accentText;
  final Color focus;
  final Color link;
  final Color linkLine;
  final Color codeFill;
  final Color quoteRail;
  final Color backdrop;
  final Color error;
  // A status dot that says all is well.
  final Color ok;
  // A status mark asking the user to act, at 3:1 or more on the sidebar.
  final Color attention;

  static const light = Palette(
    page: Color(0xFFFFFFFF),
    sidebar: Hue.stone50,
    raised: Color(0xFFFFFFFF),
    hover: Color(0xB3E7E5E4),
    selected: Hue.stone200,
    border: Hue.stone200,
    fieldLine: Hue.stone300,
    text: Hue.stone800,
    muted: Hue.stone600,
    faint: Hue.stone500,
    accent: Hue.indigo500,
    accentText: Hue.indigo600,
    focus: Hue.indigo600,
    link: Hue.indigo700,
    linkLine: Hue.indigo300,
    codeFill: Hue.stone100,
    quoteRail: Hue.stone300,
    backdrop: Color(0x4D0C0A09),
    error: Hue.red700,
    ok: Hue.emerald600,
    attention: Hue.amber700,
  );

  static const dark = Palette(
    page: Hue.stone950,
    sidebar: Hue.stone900,
    raised: Hue.stone900,
    hover: Hue.stone800,
    selected: Hue.stone800,
    border: Hue.stone800,
    fieldLine: Hue.stone700,
    text: Hue.stone100,
    muted: Hue.stone300,
    faint: Hue.stone400,
    accent: Hue.indigo400,
    accentText: Hue.indigo400,
    focus: Hue.indigo400,
    link: Hue.indigo300,
    linkLine: Hue.indigo900,
    codeFill: Hue.stone900,
    quoteRail: Hue.stone700,
    backdrop: Color(0x80000000),
    error: Hue.red300,
    ok: Hue.emerald500,
    attention: Hue.amber400,
  );

  // A control that is off: faded to this share.
  static const disabledOpacity = 0.55;
  static const clear = Color(0x00000000);

  // Tag and status fills with their ink, at 4.5:1 or more.
  Tones get tones => identical(this, dark) ? Tones.dark : Tones.light;

  // A callout's accent by its kind, as src/styles.css tints them.
  Color callout(String kind) => switch (kind.toUpperCase()) {
    'TIP' => Hue.emerald600,
    'WARNING' => Hue.amber600,
    'ERROR' => error,
    _ => accent,
  };

  // The bar and tint a calendar's swatch gives its events; stone for none or an unknown name.
  CalendarTone calendarTone(String? name) => CalendarColours.of(this, name);

  static Palette of(BuildContext context) =>
      MediaQuery.platformBrightnessOf(context) == Brightness.dark ? dark : light;
}

// A calendar's bar (also its swatch) and the tint under its events.
typedef CalendarTone = ({Color bar, Color tint});

// The calendars' eight named swatches, stored by name in a calendar page's `color`. Bars
// are Tailwind's 600s in light and 400s in dark, 3:1 or more against the page; the tint is
// the bar at a low alpha, under the page's own text. Stone is My events'.
abstract final class CalendarColours {
  static const names = ['red', 'orange', 'amber', 'green', 'teal', 'blue', 'violet', 'pink'];
  // The name of My events' swatch, which no calendar can take.
  static const stone = 'stone';

  static const _light = {
    'red': Color(0xFFDC2626),
    'orange': Color(0xFFEA580C),
    'amber': Color(0xFFD97706),
    'green': Color(0xFF16A34A),
    'teal': Color(0xFF0D9488),
    'blue': Color(0xFF2563EB),
    'violet': Color(0xFF7C3AED),
    'pink': Color(0xFFDB2777),
    stone: Hue.stone500,
  };
  static const _dark = {
    'red': Color(0xFFF87171),
    'orange': Color(0xFFFB923C),
    'amber': Color(0xFFFBBF24),
    'green': Color(0xFF4ADE80),
    'teal': Color(0xFF2DD4BF),
    'blue': Color(0xFF60A5FA),
    'violet': Color(0xFFA78BFA),
    'pink': Color(0xFFF472B6),
    stone: Hue.stone400,
  };

  static CalendarTone of(Palette palette, String? name) {
    final dark = identical(palette, Palette.dark);
    final bar = (dark ? _dark : _light)[name] ?? (dark ? Hue.stone400 : Hue.stone500);
    return (bar: bar, tint: bar.withAlpha(dark ? 0x40 : 0x24));
  }
}

// A soft fill and the ink read on it.
typedef Tone = ({Color fill, Color ink});

// Tailwind's 100 fills under 800 ink in light, 950 fills under 200 ink in dark.
@immutable
class Tones {
  const Tones._({
    required this.neutral,
    required this.blue,
    required this.amber,
    required this.green,
    required this.red,
  });

  final Tone neutral;
  final Tone blue;
  final Tone amber;
  final Tone green;
  final Tone red;

  List<Tone> get all => [neutral, blue, amber, green, red];

  static const light = Tones._(
    neutral: (fill: Hue.stone100, ink: Hue.stone700),
    blue: (fill: Color(0xFFE0E7FF), ink: Color(0xFF3730A3)),
    amber: (fill: Color(0xFFFEF3C7), ink: Color(0xFF92400E)),
    green: (fill: Color(0xFFD1FAE5), ink: Color(0xFF065F46)),
    red: (fill: Color(0xFFFEE2E2), ink: Color(0xFF991B1B)),
  );

  static const dark = Tones._(
    neutral: (fill: Hue.stone800, ink: Hue.stone200),
    blue: (fill: Color(0xFF1E1B4B), ink: Hue.indigo200),
    amber: (fill: Color(0xFF451A03), ink: Color(0xFFFDE68A)),
    green: (fill: Color(0xFF022C22), ink: Color(0xFFA7F3D0)),
    red: (fill: Color(0xFF450A0A), ink: Color(0xFFFECACA)),
  );
}

// Shadows: `raised` for menus, cards and dragged rows; `overlay` for sheets, the palette and
// notices. Darker in dark mode, where a stone shadow wouldn't show.
abstract final class Elevation {
  static const _raisedLight = [
    BoxShadow(color: Color(0x261C1917), blurRadius: 20, offset: Offset(0, 6)),
  ];
  static const _raisedDark = [
    BoxShadow(color: Color(0x66000000), blurRadius: 20, offset: Offset(0, 6)),
  ];
  static const _overlayLight = [
    BoxShadow(color: Color(0x331C1917), blurRadius: 32, offset: Offset(0, 12)),
  ];
  static const _overlayDark = [
    BoxShadow(color: Color(0x80000000), blurRadius: 32, offset: Offset(0, 12)),
  ];

  static List<BoxShadow> raised(Palette palette) =>
      identical(palette, Palette.dark) ? _raisedDark : _raisedLight;

  static List<BoxShadow> overlay(Palette palette) =>
      identical(palette, Palette.dark) ? _overlayDark : _overlayLight;
}

// Spacing on Tailwind's 4 px scale, and the shapes the React app uses.
abstract final class Space {
  static const xxs = 2.0;
  static const xs = 4.0;
  static const tight = 6.0;
  static const sm = 8.0;
  static const snug = 10.0;
  static const md = 12.0;
  static const lg = 16.0;
  static const xl = 24.0;
  static const xxl = 32.0;
  static const radiusSm = 6.0;
  static const radius = 8.0;
  static const radiusLg = 16.0;
  // Sidebar width: 21.6 rem, narrower only in windows under 1280 px, never below 14.4 rem.
  static const sidebarMax = 345.6;
  static const sidebarMin = 230.4;
  // Medium note width, the default (docs/03 §4, Note Width).
  static const noteWidth = 864.0;
  static const tabHeight = 40.0;
  static const rowHeight = 30.0;
}

abstract final class Font {
  static const family = 'Inter';
  static const mono = 'monospace';
  static const monoFallback = ['DejaVu Sans Mono', 'Menlo', 'Consolas'];
  static const serif = 'serif';
  static const serifFallback = ['DejaVu Serif', 'Georgia', 'Times New Roman'];
  static const ui = 14.0;
  static const small = 12.0;
  static const body = 16.0;
  static const bodyHeight = 1.65;
  // A panel's or dialog's heading.
  static const heading = body + 2;
  // A note's title.
  static const title = 34.0;

  // A note's title, as the page, a folder and its loading state show it.
  static TextStyle titleStyle(Color color) => TextStyle(
    fontSize: title,
    fontWeight: FontWeight.w600,
    height: 1.2,
    letterSpacing: -0.6,
    color: color,
  );

  // Controls' text: a phone's body size, so it reads at arm's length.
  static double uiFor(BuildContext context) => isPhone(context) ? body : ui;

  // A view's own title, as Calendar's and Tasks'.
  static double pageTitle(BuildContext context) => isPhone(context) ? 22 : 26;
}
