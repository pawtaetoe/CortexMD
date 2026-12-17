// Settings → Advanced growing its body open with a fade and easing it shut.
import 'package:cortexmd/src/ui/settings/advanced_settings.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/kit/motion.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/shell_harness.dart';

void main() {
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
