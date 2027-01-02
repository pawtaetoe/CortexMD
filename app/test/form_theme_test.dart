// Tooltips and text fields take the app's own look from the theme, in light and dark.
import 'package:cortexmd/src/ui/kit/field_border.dart';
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

      testWidgets('a field has an outline, and a focus ring outside it', (tester) async {
        tester.platformDispatcher.platformBrightnessTestValue = brightness;
        addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
        await pumpShell(tester);

        final field = _theme(tester).inputDecorationTheme;
        final border = field.border! as WidgetStateInputBorder;
        FieldBorder of(Set<WidgetState> states) => border.resolve(states) as FieldBorder;
        BorderSide side(Set<WidgetState> states) => of(states).borderSide;

        expect(side({}).color, palette.outline);
        expect(side({}).width, 1);
        expect(of({}).ring, isNull);
        expect(side({WidgetState.focused}).color, palette.outline);
        expect(of({WidgetState.focused}).ring, palette.focus);
        expect(side({WidgetState.error}).color, palette.error);
        expect(side({WidgetState.error}).width, 2);
        expect(of({WidgetState.error, WidgetState.focused}).ring, palette.focus);
        expect(field.hintStyle!.color, palette.faint);
        expect(field.isDense, isTrue);
      });
    });
  }

  // The ring takes the outer 2 px, then a 2 px gap, then the field's own edge.
  test('the focus ring leaves a gap round the field edge', () {
    final rect = const Offset(0, 0) & const Size(100, 40);
    expect(
      (Canvas canvas) => fieldBorder(Palette.light, focused: true).paint(canvas, rect),
      paints
        ..drrect(
          color: Palette.light.focus,
          outer: RRect.fromRectAndRadius(rect, const Radius.circular(Space.radius)),
        )
        // A 1 px edge strokes down its middle, so 4.5 px in.
        ..rrect(
          color: Palette.light.outline,
          rrect: RRect.fromRectAndRadius(
            rect.deflate(4.5),
            const Radius.circular(Space.radius - 0.5),
          ),
        ),
    );
  });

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
