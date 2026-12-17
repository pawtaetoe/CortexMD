// Menus, panels and the editor's floating menus pop open on `Motion.popSpring`: grown from
// 0.95 and faded in, reversing from where they show when closed mid-way; a fade alone under
// reduced motion.
import 'package:cortexmd/src/editor/widgets/floating_menu.dart' show Anchored;
import 'package:cortexmd/src/ui/kit/motion.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

Future<void> _pumpButton(WidgetTester tester, {bool reduced = false}) => tester.pumpWidget(
  MaterialApp(
    // Over the navigator, as the platform's setting is, so menus see it too.
    builder: (context, child) => MediaQuery(
      data: MediaQuery.of(context).copyWith(disableAnimations: reduced),
      child: child!,
    ),
    home: Scaffold(
      body: Center(
        child: Builder(
          builder: (context) => TextButton(
            onPressed: () => showMenuFrom(context, [MenuEntry('Rename', () {})]),
            child: const Text('Open'),
          ),
        ),
      ),
    ),
  ),
);

Animation<double> _menuAnimation(WidgetTester tester) =>
    ModalRoute.of(tester.element(find.text('Rename')))!.animation!;

// The scale the menu's card shows at across, 1 when nothing grows it.
double _menuScale(WidgetTester tester) => tester
    .widgetList<Transform>(find.ancestor(of: find.text('Rename'), matching: find.byType(Transform)))
    .fold(1, (scale, each) => scale * each.transform.entry(0, 0));

void main() {
  testWidgets('a menu grows from 0.95 and settles whole', (tester) async {
    await _pumpButton(tester);
    await tester.tap(find.text('Open'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 16));
    final early = _menuScale(tester);
    expect(early, greaterThanOrEqualTo(Motion.popScale));
    expect(early, lessThan(1));
    await tester.pumpAndSettle();
    expect(_menuAnimation(tester).value, 1);
    expect(_menuScale(tester), 1);
  });

  testWidgets('a menu closed while opening turns back from where it shows', (tester) async {
    await _pumpButton(tester);
    await tester.tap(find.text('Open'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 40));
    final animation = _menuAnimation(tester);
    final before = animation.value;
    expect(before, inExclusiveRange(0, 1));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 16));
    expect(animation.value, lessThanOrEqualTo(before + 0.1));
    await tester.pumpAndSettle();
    expect(find.text('Rename'), findsNothing);
  });

  testWidgets('under reduced motion a menu only fades', (tester) async {
    await _pumpButton(tester, reduced: true);
    await tester.tap(find.text('Open'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 16));
    expect(_menuScale(tester), 1);
    await tester.pumpAndSettle();
    expect(find.text('Rename'), findsOneWidget);
  });

  group('a floating menu', () {
    Future<void> pumpAnchored(WidgetTester tester, Rect anchor) => tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: MediaQuery(
          data: const MediaQueryData(size: Size(800, 600)),
          child: Stack(
            children: [
              Positioned.fill(
                child: Anchored(
                  anchor: anchor,
                  child: const SizedBox(width: 100, height: 80, child: Text('Card')),
                ),
              ),
            ],
          ),
        ),
      ),
    );

    testWidgets('below its anchor comes down into place, then paints plainly', (tester) async {
      await pumpAnchored(tester, const Rect.fromLTWH(100, 100, 10, 20));
      await tester.pump(const Duration(milliseconds: 16));
      final early = tester.getRect(find.text('Card'));
      // Above its place, and narrower, growing from the anchor's side.
      expect(early.top, lessThan(126));
      expect(early.width, lessThan(100));
      expect(early.left, moreOrLessEquals(100));
      expect(tester.layers.whereType<OpacityLayer>(), isNotEmpty);
      await tester.pumpAndSettle();
      expect(tester.getRect(find.text('Card')), const Rect.fromLTWH(100, 126, 100, 80));
      expect(tester.layers.whereType<OpacityLayer>(), isEmpty);
    });

    testWidgets('over its anchor near the bottom comes up into place', (tester) async {
      await pumpAnchored(tester, const Rect.fromLTWH(100, 560, 10, 20));
      await tester.pump(const Duration(milliseconds: 16));
      // Below its place, its foot nearest the anchor.
      expect(tester.getRect(find.text('Card')).bottom, greaterThan(560 - 6));
      await tester.pumpAndSettle();
      expect(tester.getRect(find.text('Card')).bottom, 560 - 6);
    });
  });
}
