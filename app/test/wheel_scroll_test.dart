// Mouse-wheel momentum: a slow notch scrolls its own distance smoothly, notches add to the
// speed already there, a fast spin goes farther, an end stretches and springs back, turning
// back stops the run, and reduced motion and a trackpad's scroll events keep Flutter's jump.
import 'package:cortexmd/src/ui/kit/app_scroll.dart';
import 'package:cortexmd/src/ui/kit/wheel_scroll.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

class _Binding extends AutomatedTestWidgetsFlutterBinding with MomentumBinding {}

const _row = 50.0;

Future<ScrollController> _list(WidgetTester tester) async {
  final controller = ScrollController();
  addTearDown(controller.dispose);
  await tester.pumpWidget(
    MaterialApp(
      scrollBehavior: const AppScrollBehavior(),
      home: ListView(
        controller: controller,
        children: [for (var i = 0; i < 100; i++) SizedBox(height: _row, child: Text('row $i'))],
      ),
    ),
  );
  return controller;
}

Future<void> _turn(
  WidgetTester tester,
  double dy,
  Duration at, {
  PointerDeviceKind kind = PointerDeviceKind.mouse,
}) async {
  final pointer = TestPointer(1, kind);
  await tester.sendEventToBinding(pointer.hover(const Offset(400, 300)));
  await tester.sendEventToBinding(pointer.scroll(Offset(0, dy), timeStamp: at));
}

void main() {
  _Binding();

  testWidgets('a slow notch scrolls its own distance, over several frames', (tester) async {
    final list = await _list(tester);

    await _turn(tester, 50, Duration.zero);
    await tester.pump();

    expect(list.offset, inExclusiveRange(0, 50));

    await tester.pumpAndSettle();

    expect(list.offset, closeTo(50, 1));
  });

  testWidgets('a notch while the list still moves adds to its speed', (tester) async {
    final list = await _list(tester);

    await _turn(tester, 50, Duration.zero);
    await tester.pump(const Duration(milliseconds: 30));
    await _turn(tester, 50, const Duration(milliseconds: 200));
    await tester.pumpAndSettle();

    expect(list.offset, closeTo(100, 1));
  });

  testWidgets('a fast spin goes farther than its notches', (tester) async {
    final list = await _list(tester);

    for (var notch = 0; notch < 5; notch++) {
      await _turn(tester, 50, Duration(milliseconds: 20 * notch));
    }
    await tester.pumpAndSettle();

    expect(list.offset, greaterThan(2 * 5 * 50));
  });

  testWidgets('running past the end stretches, then springs back to it', (tester) async {
    final list = await _list(tester);
    final end = list.position.maxScrollExtent;
    list.jumpTo(end - 20);

    await _turn(tester, 200, Duration.zero);
    var furthest = 0.0;
    for (var frame = 0; frame < 30; frame++) {
      await tester.pump(const Duration(milliseconds: 16));
      if (list.offset > furthest) furthest = list.offset;
    }
    await tester.pumpAndSettle();

    expect(furthest, greaterThan(end + 1));
    expect(list.offset, end);
  });

  testWidgets('turning back stops the run and goes back one notch', (tester) async {
    final list = await _list(tester);
    list.jumpTo(200);

    await _turn(tester, 50, Duration.zero);
    await tester.pump();
    final turnedAt = list.offset;
    expect(turnedAt, inExclusiveRange(200, 250));
    await _turn(tester, -50, const Duration(milliseconds: 200));
    await tester.pumpAndSettle();

    expect(list.offset, closeTo(turnedAt - 50, 1));
  });

  testWidgets('under reduced motion a notch jumps at once', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(
      disableAnimations: true,
    );
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    final list = await _list(tester);

    await _turn(tester, 50, Duration.zero);

    expect(list.offset, 50);
  });

  testWidgets('a trackpad’s scroll event (the web’s) keeps Flutter’s own scrolling', (
    tester,
  ) async {
    final list = await _list(tester);

    await _turn(tester, 50, Duration.zero, kind: PointerDeviceKind.trackpad);

    expect(list.offset, 50);
  });
}
