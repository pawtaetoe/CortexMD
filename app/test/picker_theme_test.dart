// The date and time pickers in the app's own colours and corners, and Settings → Advanced
// showing its body at once with a fade, not by growing.
import 'package:cortexmd/src/ui/settings/advanced_settings.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/shell_harness.dart';

ThemeData _theme(WidgetTester tester) => Theme.of(tester.element(find.byType(Shell)));

void main() {
  for (final (name, brightness, palette) in [
    ('light', Brightness.light, Palette.light),
    ('dark', Brightness.dark, Palette.dark),
  ]) {
    testWidgets('the pickers take the $name palette and 10 px corners', (tester) async {
      tester.platformDispatcher.platformBrightnessTestValue = brightness;
      addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
      await pumpShell(tester);

      final date = _theme(tester).datePickerTheme;
      expect(date.backgroundColor, palette.raised);
      expect(date.surfaceTintColor, Colors.transparent);
      expect(date.shape, RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)));
      expect(date.dayBackgroundColor?.resolve({WidgetState.selected}), palette.accentFill);
      expect(date.dayBackgroundColor?.resolve({}), Colors.transparent);

      final time = _theme(tester).timePickerTheme;
      expect(time.backgroundColor, palette.raised);
      expect(time.shape, RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)));
      expect(time.dialHandColor, palette.accentFill);
    });
  }

  testWidgets('Advanced opens at full height at once, fading in', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();
    final settings = find
        .descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable))
        .first;
    await tester.scrollUntilVisible(find.text('Advanced'), 300, scrollable: settings);
    await tester.pumpAndSettle();
    expect(find.text('Save token'), findsNothing);

    await tester.tap(find.text('Advanced'));
    // One frame in: the body is laid out in full, only its opacity is still rising.
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 16));
    // The outermost Opacity is the fade.
    final body = find
        .descendant(of: find.byType(AdvancedSettings), matching: find.byType(Opacity))
        .first;
    expect(tester.widget<Opacity>(body).opacity, inInclusiveRange(0.01, 0.99));
    expect(
      find.descendant(of: find.byType(AdvancedSettings), matching: find.byType(AnimatedSize)),
      findsNothing,
    );
    expect(find.text('GitHub'), findsOneWidget);

    await tester.pumpAndSettle();
    expect(tester.widget<Opacity>(body).opacity, 1);
  });
}
