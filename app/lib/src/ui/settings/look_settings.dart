// Settings → Look: the theme, and every page's width, font and text size on this device.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../state/appearance.dart';
import '../kit/choice_strip.dart';
import '../layout.dart';
import '../page/look_names.dart';
import 'settings_parts.dart';

String themeName(ThemeChoice choice) => switch (choice) {
  ThemeChoice.light => 'Light',
  ThemeChoice.dark => 'Dark',
  ThemeChoice.system => 'Same as device',
};

class LookSettings extends StatelessWidget {
  const LookSettings({super.key, required this.appearance});

  final Appearance appearance;

  @override
  Widget build(BuildContext context) => SettingsSection(
    note:
        'How pages look on this device. A page’s own menu can give it another font and text size.',
    children: [
      SettingsRows([
        _Choice(
          label: 'Theme',
          values: const [ThemeChoice.light, ThemeChoice.dark, ThemeChoice.system],
          nameOf: themeName,
          chosen: appearance.theme,
          onChosen: appearance.setTheme,
        ),
        _Choice(
          label: 'Page width',
          values: PageWidth.values,
          nameOf: (width) => switch (width) {
            PageWidth.small => 'Small',
            PageWidth.medium => 'Medium',
            PageWidth.large => 'Large',
          },
          spokenOf: widthSpoken,
          chosen: appearance.width,
          onChosen: appearance.setWidth,
        ),
        _Choice(
          label: 'Page font',
          values: NoteFont.values,
          nameOf: fontName,
          chosen: appearance.font,
          onChosen: appearance.setFont,
        ),
        _Choice(
          label: 'Text size',
          values: TextSize.values,
          nameOf: (size) => switch (size) {
            TextSize.small => 'Small',
            TextSize.medium => 'Medium',
            TextSize.large => 'Large',
          },
          spokenOf: sizeSpoken,
          chosen: appearance.size,
          onChosen: appearance.setSize,
        ),
      ]),
    ],
  );
}

// A setting chosen on a strip, which a phone shows across the screen.
class _Choice<T> extends StatelessWidget {
  const _Choice({
    required this.label,
    required this.values,
    required this.nameOf,
    required this.chosen,
    required this.onChosen,
    this.spokenOf,
  });

  final String label;
  final List<T> values;
  final String Function(T value) nameOf;
  final String Function(T value)? spokenOf;
  final ValueListenable<T> chosen;
  final ValueChanged<T> onChosen;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<T>(
    valueListenable: chosen,
    builder: (context, now, _) => SettingsRow(
      label: label,
      child: ChoiceStrip<T>(
        label: label,
        values: values,
        nameOf: nameOf,
        spokenOf: spokenOf,
        chosen: now,
        onChosen: onChosen,
        fills: isPhone(context),
      ),
    ),
  );
}
