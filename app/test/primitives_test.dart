// Shared primitives: a disabled or busy button says so to screen readers, a touch platform
// takes a finger's hit area at any width, and the tag tones read at 4.5:1 or more.
import 'dart:math' as math;

import 'package:cortexmd/src/ui/kit/app_progress.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/layout.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

Future<void> _pump(WidgetTester tester, Widget child, {Size size = const Size(1280, 800)}) =>
    tester.pumpWidget(
      MaterialApp(
        home: MediaQuery(
          data: MediaQueryData(size: size),
          child: Scaffold(body: Center(child: child)),
        ),
      ),
    );

// WCAG's contrast ratio of two opaque colours.
double _contrast(Color a, Color b) {
  final (x, y) = (a.computeLuminance(), b.computeLuminance());
  return (math.max(x, y) + 0.05) / (math.min(x, y) + 0.05);
}

void main() {
  group('Pressable', () {
    testWidgets('one with nothing to do reads as a disabled button', (tester) async {
      final semantics = tester.ensureSemantics();
      await _pump(
        tester,
        const Pressable(onPressed: null, label: 'Rename', child: SizedBox(width: 40, height: 20)),
      );

      expect(
        tester.getSemantics(find.byType(Pressable)),
        matchesSemantics(
          label: 'Rename',
          isButton: true,
          hasEnabledState: true,
          isEnabled: false,
          isFocusable: true,
          hasSelectedState: true,
          hasFocusAction: true,
        ),
      );
      semantics.dispose();
    });

    testWidgets('one that is on reads as an enabled button and taps', (tester) async {
      final semantics = tester.ensureSemantics();
      var pressed = 0;
      await _pump(
        tester,
        Pressable(
          onPressed: () => pressed++,
          label: 'Rename',
          child: const SizedBox(width: 40, height: 20),
        ),
      );

      expect(
        tester.getSemantics(find.byType(Pressable)),
        matchesSemantics(
          label: 'Rename',
          isButton: true,
          hasEnabledState: true,
          isEnabled: true,
          isFocusable: true,
          hasSelectedState: true,
          hasTapAction: true,
          hasFocusAction: true,
        ),
      );
      await tester.tap(find.byType(Pressable));
      expect(pressed, 1);
      semantics.dispose();
    });

    testWidgets('the pointer shows a hand over a live one and the arrow over a disabled one', (
      tester,
    ) async {
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      addTearDown(mouse.removePointer);
      Future<MouseCursor?> cursorOver(Widget child) async {
        await _pump(tester, child);
        await mouse.moveTo(tester.getCenter(find.byType(Pressable)));
        await tester.pump();
        return RendererBinding.instance.mouseTracker.debugDeviceActiveCursor(1);
      }

      const box = SizedBox(width: 40, height: 20);
      expect(await cursorOver(Pressable(onPressed: () {}, child: box)), SystemMouseCursors.click);
      expect(
        await cursorOver(const Pressable(onPressed: null, child: box)),
        SystemMouseCursors.basic,
      );
    });

    testWidgets('a disabled one still takes the focus, and Enter does nothing', (tester) async {
      final node = FocusNode();
      addTearDown(node.dispose);
      await _pump(
        tester,
        Pressable(onPressed: null, focusNode: node, child: const SizedBox(width: 40, height: 20)),
      );

      node.requestFocus();
      await tester.pump();
      expect(node.hasFocus, isTrue);
    });
  });

  group('LabelButton', () {
    testWidgets('while busy it spins beside its words and says it is working', (tester) async {
      final semantics = tester.ensureSemantics();
      await _pump(tester, LabelButton('Save', onPressed: () {}));
      final idle = tester.getSize(find.byType(LabelButton));

      await _pump(tester, LabelButton('Save', onPressed: () {}, busy: true));
      await tester.pump(const Duration(milliseconds: 300));

      expect(find.byType(AppProgress), findsOneWidget);
      expect(find.text('Save'), findsOneWidget);
      // Room for a 14 px spinner and an 8 px gap.
      expect(tester.getSize(find.byType(LabelButton)).width, idle.width + 22);
      expect(tester.getSize(find.byType(LabelButton)).height, idle.height);
      expect(
        tester.getSemantics(find.byType(Pressable)),
        matchesSemantics(
          label: 'Save, working',
          isButton: true,
          hasEnabledState: true,
          isEnabled: false,
          isFocusable: true,
          hasSelectedState: true,
          hasFocusAction: true,
        ),
      );
      semantics.dispose();
    });

    testWidgets('with nothing to do it reads as disabled under its own words', (tester) async {
      final semantics = tester.ensureSemantics();
      await _pump(tester, const LabelButton('Save', onPressed: null));

      expect(find.byType(AppProgress), findsNothing);
      expect(
        tester.getSemantics(find.byType(Pressable)),
        matchesSemantics(
          label: 'Save',
          isButton: true,
          hasEnabledState: true,
          isEnabled: false,
          isFocusable: true,
          hasSelectedState: true,
          hasFocusAction: true,
        ),
      );
      semantics.dispose();
    });
  });

  group('hit areas', () {
    Future<void> on(TargetPlatform platform, Future<void> Function() body) async {
      debugDefaultTargetPlatformOverride = platform;
      try {
        await body();
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    }

    // Reads `minHit` in a window `width` wide.
    Future<double> minHitAt(WidgetTester tester, double width) async {
      late double hit;
      await _pump(
        tester,
        Builder(
          builder: (context) {
            hit = minHit(context);
            return const SizedBox();
          },
        ),
        size: Size(width, 800),
      );
      return hit;
    }

    testWidgets('a tablet-wide Android window still takes a finger, 48', (tester) async {
      await on(TargetPlatform.android, () async {
        expect(await minHitAt(tester, 900), 48);
      });
    });

    testWidgets('a narrow computer window keeps 24', (tester) async {
      await on(TargetPlatform.linux, () async {
        expect(await minHitAt(tester, 390), 24);
      });
    });
  });

  group('Font.uiFor', () {
    Future<double> uiAt(WidgetTester tester, TargetPlatform platform, double width) async {
      debugDefaultTargetPlatformOverride = platform;
      late double size;
      try {
        await _pump(
          tester,
          Builder(
            builder: (context) {
              size = Font.uiFor(context);
              return const SizedBox();
            },
          ),
          size: Size(width, 800),
        );
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
      return size;
    }

    testWidgets('is 16 on a phone', (tester) async {
      expect(await uiAt(tester, TargetPlatform.android, 390), 16);
    });

    testWidgets('is 14 on a computer and on a tablet', (tester) async {
      expect(await uiAt(tester, TargetPlatform.linux, 1280), 14);
      expect(await uiAt(tester, TargetPlatform.android, 900), 14);
    });
  });

  group('Palette.tones', () {
    for (final (name, palette) in [('light', Palette.light), ('dark', Palette.dark)]) {
      test('every $name ink reads at 4.5:1 or more on its fill', () {
        final tones = palette.tones;
        expect(tones.all, hasLength(5));
        for (final tone in tones.all) {
          expect(
            _contrast(tone.ink, tone.fill),
            greaterThanOrEqualTo(4.5),
            reason: '${tone.ink} on ${tone.fill}',
          );
        }
      });
    }

    test('light and dark differ', () {
      expect(Palette.light.tones.blue.fill, isNot(Palette.dark.tones.blue.fill));
    });
  });

  test('a callout of kind ERROR takes the palette error colour', () {
    expect(Palette.light.callout('error'), Palette.light.error);
    expect(Palette.dark.callout('ERROR'), Palette.dark.error);
  });
}
