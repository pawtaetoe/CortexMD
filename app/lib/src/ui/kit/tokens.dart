// The app's look, as docs/design.md sets it: a sheet of paper on a tinted desk; ink is
// people, blueprint is agents.
import 'package:flutter/widgets.dart';

import '../layout.dart';

// Tailwind's colours, for calendar colours only.
abstract final class Hue {
  static const stone400 = Color(0xFFA8A29E);
  static const stone500 = Color(0xFF78716C);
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
    required this.lifted,
    required this.chip,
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
    required this.agent,
    required this.agentWash,
  });

  // A filled button's colours, `onAccent` on them at 4.5:1 or more.
  Color get accentFill => text;
  Color get accentHover => muted;
  Color get errorFill => error;
  Color get errorHover => Color.lerp(error, text, 0.2)!;
  Color get onAccent => page;

  // The edge of fields, checkboxes, tags and outlined buttons.
  Color get outline => fieldLine;
  // A warning, always with an icon and words.
  Color get warn => attention;

  // The sheet.
  final Color page;
  // The desk: the sidebar, the tabs and a phone's bottom bar.
  final Color sidebar;
  final Color raised;
  final Color hover;
  final Color selected;
  // The current row on the desk and the chosen part of a strip, with `Elevation.lift`.
  final Color lifted;
  // Tags, strips of choices and quiet buttons.
  final Color chip;
  final Color border;
  // A text field's outline, 3:1 or more so a field shows beside its fill.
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
  // A status mark asking the user to act, at 4.5:1 or more.
  final Color attention;
  // Agent text, rail, underline and mark; nothing else is blueprint.
  final Color agent;
  // The range an agent comments on.
  final Color agentWash;

  static const light = Palette(
    page: Color(0xFFFFFFFF),
    sidebar: Color(0xFFE8EEEA),
    raised: Color(0xFFFFFFFF),
    hover: Color(0xFFF0F4F1),
    selected: Color(0xFFDFE7E2),
    lifted: Color(0xFFFFFFFF),
    chip: Color(0xFFE8EEEA),
    border: Color(0xFFE1E8E3),
    fieldLine: Color(0xFF6E7B73),
    text: Color(0xFF18211C),
    muted: Color(0xFF4C5851),
    faint: Color(0xFF5B6760),
    accent: Color(0xFF18211C),
    accentText: Color(0xFF18211C),
    focus: Color(0xFF18211C),
    link: Color(0xFF18211C),
    linkLine: Color(0xFF18211C),
    codeFill: Color(0xFFF2F6F3),
    quoteRail: Color(0xFFCBD6CF),
    backdrop: Color(0x4018211C),
    error: Color(0xFFB3261E),
    ok: Color(0xFF1C7046),
    attention: Color(0xFF8A5200),
    agent: Color(0xFF0A6577),
    agentWash: Color(0xFFE3F2F5),
  );

  static const dark = Palette(
    page: Color(0xFF1A1F1C),
    sidebar: Color(0xFF0F1311),
    raised: Color(0xFF232926),
    hover: Color(0xFF2A312D),
    selected: Color(0xFF323A35),
    lifted: Color(0xFF323A35),
    chip: Color(0xFF2A312D),
    border: Color(0xFF323A35),
    fieldLine: Color(0xFF7B8780),
    text: Color(0xFFE8EEEA),
    muted: Color(0xFFAFBAB3),
    faint: Color(0xFF98A49D),
    accent: Color(0xFFE8EEEA),
    accentText: Color(0xFFE8EEEA),
    focus: Color(0xFFE8EEEA),
    link: Color(0xFFE8EEEA),
    linkLine: Color(0xFFE8EEEA),
    codeFill: Color(0xFF202622),
    quoteRail: Color(0xFF424C46),
    backdrop: Color(0x80000000),
    error: Color(0xFFFF9086),
    ok: Color(0xFF74D3A0),
    attention: Color(0xFFF0B95A),
    agent: Color(0xFF72CDDF),
    agentWash: Color(0xFF103037),
  );

  // A text link or action with no button shape.
  TextStyle linkWords([double? size]) => TextStyle(
    fontSize: size,
    color: link,
    decoration: TextDecoration.underline,
    decorationColor: linkLine,
  );

  static const clear = Color(0x00000000);

  // A callout's accent by its kind, as src/styles.css tints them.
  Color callout(String kind) => switch (kind.toUpperCase()) {
    'TIP' => ok,
    'WARNING' => warn,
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
// are Tailwind's 600s in light (amber and green darkened) and 400s in dark, 3:1 or more
// against the page and sidebar; the tint is
// the bar at a low alpha, under the page's own text. Stone is My events'. 'teal' is drawn
// a deep emerald and 'blue' cobalt, clear of green, violet and blueprint; the stored names stay.
abstract final class CalendarColours {
  static const names = ['red', 'orange', 'amber', 'green', 'teal', 'blue', 'violet', 'pink'];
  // The name of My events' swatch, which no calendar can take.
  static const stone = 'stone';

  static const _light = {
    'red': Color(0xFFDC2626),
    'orange': Color(0xFFEA580C),
    'amber': Color(0xFFC56B05),
    'green': Color(0xFF14984A),
    'teal': Color(0xFF007A41),
    'blue': Color(0xFF1D4ED8),
    'violet': Color(0xFF7C3AED),
    'pink': Color(0xFFDB2777),
    stone: Hue.stone500,
  };
  static const _dark = {
    'red': Color(0xFFF87171),
    'orange': Color(0xFFFB923C),
    'amber': Color(0xFFFBBF24),
    'green': Color(0xFF4ADE80),
    'teal': Color(0xFF0E9F6E),
    'blue': Color(0xFF3B82F6),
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

// Shadows: `lift` for paper lying on the desk or a card on it; `raised` for menus and dragged rows; `overlay` for
// dialogs, sheets and notices. Darker in dark mode, where a light one wouldn't show.
abstract final class Elevation {
  static const _raisedLight = [
    BoxShadow(color: Color(0x2615181A), blurRadius: 20, offset: Offset(0, 6)),
  ];
  static const _raisedDark = [
    BoxShadow(color: Color(0x66000000), blurRadius: 20, offset: Offset(0, 6)),
  ];
  static const _overlayLight = [
    BoxShadow(color: Color(0x3315181A), blurRadius: 32, offset: Offset(0, 12)),
  ];
  static const _overlayDark = [
    BoxShadow(color: Color(0x80000000), blurRadius: 32, offset: Offset(0, 12)),
  ];

  static const _liftLight = [
    BoxShadow(color: Color(0x141A2A20), blurRadius: 3, offset: Offset(0, 1)),
    BoxShadow(color: Color(0x0D1A2A20), blurRadius: 14, offset: Offset(0, 4)),
  ];
  static const _liftDark = [
    BoxShadow(color: Color(0x59000000), blurRadius: 3, offset: Offset(0, 1)),
  ];

  // The sheet, cards, and what is current on the desk.
  static List<BoxShadow> lift(Palette palette) =>
      identical(palette, Palette.dark) ? _liftDark : _liftLight;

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
  // Marks, tags, checkboxes and inline code.
  static const radiusMark = 5.0;
  // Controls, rows, menu items and code blocks.
  static const radius = 8.0;
  // Cards and strips of choices, the padding inside them wider than a control's radius.
  static const radiusCard = 10.0;
  // The sheet, menus, dialogs and panels.
  static const radiusLg = 12.0;
  // Sidebar width: a large window widens it, a small one narrows it to 14.4 rem at least.
  static const sidebarUsual = 252.0;
  static const sidebarMin = 230.4;
  // Medium note width, the default (docs/03 §4, Note Width).
  static const noteWidth = 864.0;
  static const tabHeight = 44.0;
  // The desk showing beside the sheet.
  static const deskEdge = 8.0;
  static const rowHeight = 30.0;
}

abstract final class Font {
  static const family = 'Figtree';
  // For what Figtree lacks: Cyrillic, Greek, arrows.
  static const familyFallback = ['Inter'];
  static const mono = 'Atkinson Hyperlegible Mono';
  // A system mono first, so code keeps its columns.
  static const monoFallback = ['monospace', 'DejaVu Sans Mono', 'Menlo', 'Consolas', 'Inter'];
  static const serif = 'serif';
  static const serifFallback = ['DejaVu Serif', 'Georgia', 'Times New Roman'];
  static const ui = 14.0;
  static const small = 12.0;
  static const body = 16.0;
  static const bodyHeight = 1.7;
  // A panel's or dialog's heading.
  static const heading = body + 2;
  // The heading of a page of Settings.
  static const settingsTitle = 22.0;
  // A note's title.
  static const title = 36.0;

  // A note's title, as the page, a folder and its loading state show it.
  static TextStyle titleStyle(Color color) => TextStyle(
    fontSize: title,
    fontWeight: FontWeight.w700,
    height: 1.2,
    letterSpacing: -0.6,
    color: color,
  );

  // Controls' text: a phone's body size, so it reads at arm's length.
  static double uiFor(BuildContext context) => isPhone(context) ? body : ui;

  // A view's own title, as Calendar's and Tasks'.
  static double pageTitle(BuildContext context) => isPhone(context) ? 22 : 26;
}
