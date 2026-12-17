// Hit areas: a small Pressable grows to 24 px on a computer and a finger's size on a phone
// with transparent padding, and Android's touch target is 48.
import 'package:cortexmd/src/ui/layout.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

// Runs `body` as `platform`, putting the platform back before the test ends.
Future<void> _on(TargetPlatform platform, Future<void> Function() body) async {
  debugDefaultTargetPlatformOverride = platform;
  try {
    await body();
  } finally {
    debugDefaultTargetPlatformOverride = null;
  }
}

// A 14 px box in a Pressable with 3 px of padding, 20 px square, in a window `width` wide.
Future<void> _pump(
  WidgetTester tester, {
  required double width,
  required VoidCallback onPressed,
  bool growHit = true,
}) => tester.pumpWidget(
  MediaQuery(
    data: MediaQueryData(size: Size(width, 800)),
    child: Directionality(
      textDirection: TextDirection.ltr,
      child: Center(
        child: Pressable(
          onPressed: onPressed,
          label: 'Small',
          padding: const EdgeInsets.all(3),
          growHit: growHit,
          child: const SizedBox(width: 14, height: 14),
        ),
      ),
    ),
  ),
);

void main() {
  test('the touch target is 48 on Android and 44 on iOS', () async {
    await _on(TargetPlatform.android, () async => expect(touchTarget, 48));
    await _on(TargetPlatform.iOS, () async => expect(touchTarget, 44));
  });

  group('Pressable', () {
    testWidgets('grows to 24 px on a computer, the fill keeping its size', (tester) async {
      await _on(TargetPlatform.linux, () async {
        var pressed = 0;
        await _pump(tester, width: 1280, onPressed: () => pressed++);

        expect(tester.getSize(find.byType(Pressable)), const Size(24, 24));
        expect(tester.getSize(find.byType(AnimatedContainer)), const Size(20, 20));

        // A tap in the padding, outside the 20 px fill, still presses.
        await tester.tapAt(tester.getTopLeft(find.byType(Pressable)) + const Offset(1, 1));
        expect(pressed, 1);
      });
    });

    testWidgets('grows to a finger on a phone', (tester) async {
      await _on(TargetPlatform.android, () async {
        var pressed = 0;
        await _pump(tester, width: 390, onPressed: () => pressed++);

        expect(tester.getSize(find.byType(Pressable)), const Size(48, 48));
        expect(tester.getSize(find.byType(AnimatedContainer)), const Size(20, 20));

        await tester.tapAt(tester.getTopLeft(find.byType(Pressable)) + const Offset(2, 2));
        expect(pressed, 1);
      });
    });

    testWidgets('stays as small as it is where it opts out', (tester) async {
      await _on(TargetPlatform.android, () async {
        await _pump(tester, width: 390, onPressed: () {}, growHit: false);

        expect(tester.getSize(find.byType(Pressable)), const Size(20, 20));
      });
    });

    testWidgets('a larger one keeps its own size', (tester) async {
      await _on(TargetPlatform.linux, () async {
        await tester.pumpWidget(
          MediaQuery(
            data: const MediaQueryData(size: Size(1280, 800)),
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: Center(
                child: Pressable(onPressed: () {}, child: const SizedBox(width: 90, height: 30)),
              ),
            ),
          ),
        );

        expect(tester.getSize(find.byType(Pressable)), const Size(106, 42));
      });
    });
  });
}
