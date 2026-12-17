// Notices at the bottom of the window: errors stay until closed, a notice being read keeps
// its place, and its Dismiss button is big enough to hit.
import 'package:cortexmd/src/state/notices.dart';
import 'package:cortexmd/src/ui/kit/notice_layer.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

Future<Notices> _pump(WidgetTester tester, {Size size = const Size(1440, 900)}) async {
  tester.view
    ..physicalSize = size
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final notices = Notices();
  addTearDown(notices.dispose);
  await tester.pumpWidget(
    MaterialApp(
      home: Material(
        child: NoticeLayer(notices: notices, importing: ValueNotifier(null)),
      ),
    ),
  );
  return notices;
}

Finder _dismiss() => find.ancestor(of: find.byIcon(Icons.close), matching: find.byType(Pressable));

void main() {
  group('how long a notice stays', () {
    testWidgets('a plain one goes after 5 s, not before', (tester) async {
      final notices = await _pump(tester);
      notices.say('Copied the page.');
      await tester.pump(const Duration(milliseconds: 4900));
      expect(find.text('Copied the page.'), findsOneWidget);
      await tester.pump(const Duration(milliseconds: 200));
      expect(find.text('Copied the page.'), findsNothing);
    });

    testWidgets('one with Undo goes after 8 s, not before', (tester) async {
      final notices = await _pump(tester);
      notices.say('Moved to the Bin.', actionLabel: 'Undo', action: () async {});
      await tester.pump(const Duration(milliseconds: 7900));
      expect(find.text('Moved to the Bin.'), findsOneWidget);
      await tester.pump(const Duration(milliseconds: 200));
      expect(find.text('Moved to the Bin.'), findsNothing);
    });

    testWidgets('an error stays until it is dismissed', (tester) async {
      final notices = await _pump(tester);
      notices.error('Couldn’t save.');
      await tester.pump(const Duration(minutes: 10));
      expect(find.text('Couldn’t save.'), findsOneWidget);

      await tester.tap(find.byIcon(Icons.close));
      await tester.pumpAndSettle();
      expect(find.text('Couldn’t save.'), findsNothing);
    });
  });

  group('a notice being read', () {
    testWidgets('stays while the pointer is on it, then gets its full time again', (tester) async {
      final notices = await _pump(tester);
      notices.say('Copied the page.');
      await tester.pump();

      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      addTearDown(mouse.removePointer);
      await mouse.moveTo(tester.getCenter(find.text('Copied the page.')));
      await tester.pump(const Duration(seconds: 20));
      expect(find.text('Copied the page.'), findsOneWidget);

      await mouse.moveTo(Offset.zero);
      await tester.pump(const Duration(milliseconds: 4900));
      expect(find.text('Copied the page.'), findsOneWidget);
      await tester.pump(const Duration(milliseconds: 200));
      expect(find.text('Copied the page.'), findsNothing);
    });

    testWidgets('stays while focus is on it, then gets its full time again', (tester) async {
      final notices = await _pump(tester);
      notices.say('Copied the page.');
      await tester.pump();

      // Tab lands on its Dismiss button.
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump(const Duration(seconds: 20));
      expect(find.text('Copied the page.'), findsOneWidget);

      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pump(const Duration(milliseconds: 4900));
      expect(find.text('Copied the page.'), findsOneWidget);
      await tester.pump(const Duration(milliseconds: 200));
      expect(find.text('Copied the page.'), findsNothing);
    });

    testWidgets('only the one held stays; the others still go', (tester) async {
      final notices = await _pump(tester);
      notices.say('First.');
      notices.say('Second.');
      await tester.pump();

      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      addTearDown(mouse.removePointer);
      await mouse.moveTo(tester.getCenter(find.text('First.')));
      await tester.pump(const Duration(seconds: 6));
      expect(find.text('First.'), findsOneWidget);
      expect(find.text('Second.'), findsNothing);
      // The layout moved under the pointer, so First's time started again; end it here.
      notices.dispose();
    });
  });

  group('the Dismiss button', () {
    testWidgets('is at least 24 px on a computer', (tester) async {
      final notices = await _pump(tester);
      notices.error('Couldn’t save.');
      await tester.pump();
      final size = tester.getSize(_dismiss());
      expect(size.width, greaterThanOrEqualTo(24));
      expect(size.height, greaterThanOrEqualTo(24));
    });

    testWidgets('is a full touch target on a phone', (tester) async {
      final notices = await _pump(tester, size: const Size(390, 844));
      notices.error('Couldn’t save.');
      await tester.pump();
      final size = tester.getSize(_dismiss());
      expect(size.width, greaterThanOrEqualTo(44));
      expect(size.height, greaterThanOrEqualTo(44));
    });
  });
}
