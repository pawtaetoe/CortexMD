// Trackpad scrolling, as Settings gets it: the list follows the fingers 1:1 while they're
// down; a flick runs on after the lift on the wheel's decay, and into an end it stretches
// past it and springs back; fingers that stopped before lifting leave the list still;
// touching the trackpad again stops a run; and reduced motion keeps Flutter's own fling.
import 'package:cortexmd/src/ui/kit/app_scroll.dart';
import 'package:cortexmd/src/ui/kit/wheel_scroll.dart';
import 'package:cortexmd/src/ui/views/simple_views.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

class _Binding extends AutomatedTestWidgetsFlutterBinding with MomentumBinding {}

const _row = 50.0;
const _at = Offset(400, 300);
const _step = Duration(milliseconds: 8);

// A computer's scrolling: a scrollbar, and ends that hold.
final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

Future<ScrollPosition> _settings(WidgetTester tester) async {
  await tester.pumpWidget(
    MaterialApp(
      scrollBehavior: const AppScrollBehavior(),
      home: Material(
        child: ViewColumn(
          title: 'Settings',
          children: [for (var i = 0; i < 100; i++) SizedBox(height: _row, child: Text('row $i'))],
        ),
      ),
    ),
  );
  return tester.state<ScrollableState>(find.byType(Scrollable)).position;
}

// Two fingers moving the content up by `by`, evenly over `steps` events 8 ms apart.
Future<TestGesture> _swipe(WidgetTester tester, Offset by, {int steps = 10}) async {
  final gesture = await tester.createGesture(kind: PointerDeviceKind.trackpad);
  await gesture.panZoomStart(_at);
  for (var step = 1; step <= steps; step++) {
    await gesture.panZoomUpdate(_at, pan: by * (step / steps), timeStamp: _step * step);
  }
  return gesture;
}

// The list's furthest offset over half a second of frames, then where it settles.
Future<({double furthest, double settled})> _watch(WidgetTester tester, ScrollPosition list) async {
  var furthest = list.pixels;
  for (var frame = 0; frame < 30; frame++) {
    await tester.pump(const Duration(milliseconds: 16));
    if (list.pixels > furthest) furthest = list.pixels;
  }
  await tester.pumpAndSettle();
  return (furthest: furthest, settled: list.pixels);
}

// The last screen of the list: its end, now that its rows there are built.
Future<double> _endOf(WidgetTester tester, ScrollPosition list) async {
  list.jumpTo(list.maxScrollExtent);
  await tester.pump();
  return list.maxScrollExtent;
}

void main() {
  _Binding();

  testWidgets('the list follows the fingers 1:1', (tester) async {
    final list = await _settings(tester);

    final gesture = await _swipe(tester, const Offset(0, -12), steps: 3);

    expect(list.pixels, closeTo(12, 0.01));
    await gesture.panZoomEnd(timeStamp: _step * 4);
  }, variant: _desktop);

  testWidgets('a flick runs on after the lift for its speed times the wheel’s decay', (
    tester,
  ) async {
    final list = await _settings(tester);

    // 20 px every 8 ms: 2500 px/s, which runs on 2500 × 0.1 s = 250 px.
    final gesture = await _swipe(tester, const Offset(0, -200));
    await gesture.panZoomEnd(timeStamp: _step * 11);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 16));
    final moving = list.pixels;
    await tester.pumpAndSettle();

    expect(moving, inExclusiveRange(200, 450));
    expect(list.pixels, closeTo(450, 10));
  }, variant: _desktop);

  testWidgets('a flick into the end stretches past it, then springs back', (tester) async {
    final list = await _settings(tester);
    final end = await _endOf(tester, list);
    list.jumpTo(end - 100);

    final gesture = await _swipe(tester, const Offset(0, -80));
    await gesture.panZoomEnd(timeStamp: _step * 11);
    final run = await _watch(tester, list);

    expect(run.furthest, greaterThan(end + 1));
    expect(run.settled, end);
  }, variant: _desktop);

  testWidgets('fingers that stopped before lifting leave the list where it is', (tester) async {
    final list = await _settings(tester);

    final gesture = await _swipe(tester, const Offset(0, -200));
    await tester.pump(const Duration(milliseconds: 100));
    await gesture.panZoomEnd(timeStamp: _step * 10 + const Duration(milliseconds: 100));
    await tester.pumpAndSettle();

    expect(list.pixels, closeTo(200, 0.01));
  }, variant: _desktop);

  testWidgets('touching the trackpad again stops the run', (tester) async {
    final list = await _settings(tester);

    final flick = await _swipe(tester, const Offset(0, -200));
    await flick.panZoomEnd(timeStamp: _step * 11);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 16));
    final touch = await tester.createGesture(kind: PointerDeviceKind.trackpad);
    await touch.panZoomStart(_at, timeStamp: _step * 14);
    final stopped = list.pixels;
    await tester.pump(const Duration(milliseconds: 200));

    expect(stopped, inExclusiveRange(200, 450));
    expect(list.pixels, stopped);
    await touch.panZoomEnd(timeStamp: _step * 40);
  }, variant: _desktop);

  testWidgets('under reduced motion a flick into the end stops there', (tester) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(
      disableAnimations: true,
    );
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    final list = await _settings(tester);
    final end = await _endOf(tester, list);
    list.jumpTo(end - 100);

    final gesture = await _swipe(tester, const Offset(0, -80));
    await gesture.panZoomEnd(timeStamp: _step * 11);
    final run = await _watch(tester, list);

    expect(run.furthest, end);
    expect(run.settled, end);
  }, variant: _desktop);
}
