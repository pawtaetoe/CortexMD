// Tooltips and text fields take the app's own look from the theme, in light and dark.
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/shell_harness.dart';

ThemeData _theme(WidgetTester tester) => Theme.of(tester.element(find.byType(Shell)));

void main() {
  for (final (name, brightness, palette) in [
    ('light', Brightness.light, Palette.light),
    ('dark', Brightness.dark, Palette.dark),
  ]) {
    group('the $name theme', () {
      testWidgets('tooltips take the text colour, small type and a pause before showing', (
        tester,
      ) async {
        tester.platformDispatcher.platformBrightnessTestValue = brightness;
        addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
        await pumpShell(tester);

        final tip = _theme(tester).tooltipTheme;
        expect((tip.decoration! as BoxDecoration).color, palette.text);
        expect(tip.textStyle!.color, palette.page);
        expect(tip.textStyle!.fontSize, Font.small);
        expect(tip.waitDuration, const Duration(milliseconds: 500));
        expect(tip.triggerMode, TooltipTriggerMode.longPress);
      });

      testWidgets('a field has a hairline outline that turns to the focus colour', (tester) async {
        tester.platformDispatcher.platformBrightnessTestValue = brightness;
        addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
        await pumpShell(tester);

        final field = _theme(tester).inputDecorationTheme;
        final border = field.border! as WidgetStateInputBorder;
        BorderSide side(Set<WidgetState> states) =>
            (border.resolve(states) as OutlineInputBorder).borderSide;

        expect(side({}).color, palette.fieldLine);
        expect(side({}).width, 1);
        expect(side({WidgetState.focused}).color, palette.focus);
        expect(side({WidgetState.focused}).width, 1.5);
        expect(side({WidgetState.error}).color, palette.error);
        expect(field.hintStyle!.color, palette.faint);
        expect(field.isDense, isTrue);
      });
    });
  }

  testWidgets('a field with no border of its own is drawn with the outline', (tester) async {
    await pumpShell(tester);
    await tester.pumpWidget(
      MaterialApp(
        theme: _theme(tester),
        home: const Scaffold(
          body: Column(
            children: [
              TextField(key: ValueKey('plain')),
              TextField(
                key: ValueKey('bare'),
                decoration: InputDecoration.collapsed(hintText: 'Title'),
              ),
            ],
          ),
        ),
      ),
    );

    final plain = tester.widget<InputDecorator>(
      find.descendant(
        of: find.byKey(const ValueKey('plain')),
        matching: find.byType(InputDecorator),
      ),
    );
    final bare = tester.widget<InputDecorator>(
      find.descendant(
        of: find.byKey(const ValueKey('bare')),
        matching: find.byType(InputDecorator),
      ),
    );
    // The field's own decoration, merged with the theme's, as the field draws it.
    expect(plain.decoration.border, isA<WidgetStateInputBorder>());
    expect(bare.decoration.border, InputBorder.none);
  });
}
