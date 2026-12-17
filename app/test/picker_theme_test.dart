// The date and time pickers in the app's own colours and corners, and Settings → Advanced
// growing its body open with a fade and easing it shut.
import 'package:cortexmd/src/ui/settings/advanced_settings.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/kit/motion.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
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

  Future<void> openSettings(WidgetTester tester) async {
    await pumpShell(tester);
    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();
    final settings = find
        .descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable))
        .first;
    await tester.scrollUntilVisible(find.text('Advanced'), 300, scrollable: settings);
    await tester.pumpAndSettle();
  }

  final body = find.descendant(of: find.byType(AdvancedSettings), matching: find.byType(Reveal));
  // Settings' own heading, apart from the sidebar's GitHub group.
  final github = find.descendant(of: find.byType(AdvancedSettings), matching: find.text('GitHub'));

  double opacityOf(WidgetTester tester) => tester
      .widget<FadeTransition>(
        find.descendant(of: body, matching: find.byType(FadeTransition)).first,
      )
      .opacity
      .value;

  testWidgets('Advanced opens at its full height at once, fading in', (tester) async {
    await openSettings(tester);
    expect(find.text('Save token'), findsNothing);

    await tester.tap(find.text('Advanced'));
    await tester.pump();
    // Laid out whole in the first frame; its sections may still load and grow later.
    expect(tester.getSize(body).height, greaterThan(100));
    await tester.pump(const Duration(milliseconds: 16));

    expect(opacityOf(tester), inInclusiveRange(0.01, 0.99));
    expect(github, findsOneWidget);

    await tester.pumpAndSettle();
    expect(opacityOf(tester), 1);
  });

  testWidgets('Advanced shuts at once', (tester) async {
    await openSettings(tester);
    await tester.tap(find.text('Advanced'));
    await tester.pumpAndSettle();

    await tester.tap(find.text('Advanced'));
    await tester.pump();

    expect(github, findsNothing);
    expect(tester.getSize(body).height, 0);
  });

  testWidgets('Advanced opens and closes at once under reduced motion', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(
      disableAnimations: true,
    );
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await openSettings(tester);

    await tester.tap(find.text('Advanced'));
    await tester.pump();
    expect(github, findsOneWidget);
    await tester.tap(find.text('Advanced'));
    await tester.pump();
    expect(github, findsNothing);
  });
}
