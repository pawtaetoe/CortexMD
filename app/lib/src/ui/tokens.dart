// The app's look, from the React app's Tailwind classes (src/styles.css, src/sidebar,
// src/tabs): warm stone neutrals, one indigo accent, 6-10 px radii, hairline borders.
import 'package:flutter/widgets.dart';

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

  // A callout's accent by its kind, as src/styles.css tints them.
  Color callout(String kind) => switch (kind.toUpperCase()) {
    'TIP' => Hue.emerald600,
    'WARNING' => Hue.amber600,
    'ERROR' => Hue.rose600,
    _ => accent,
  };

  static Palette of(BuildContext context) =>
      MediaQuery.platformBrightnessOf(context) == Brightness.dark ? dark : light;
}

// Spacing on Tailwind's 4 px scale, and the shapes the React app uses.
abstract final class Space {
  static const xs = 4.0;
  static const sm = 8.0;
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
  static const title = 34.0;
}
