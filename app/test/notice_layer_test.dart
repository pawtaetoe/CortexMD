// Notices at the bottom of the window: errors stay until closed, a notice being read keeps
// its place, and its Dismiss button is big enough to hit.
import 'package:cortexmd/src/state/notices.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/notice_layer.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/layout.dart';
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

Finder _dismiss() =>
    find.ancestor(of: find.byIcon(AppIcons.close), matching: find.byType(Pressable));

// The app's arrangement: the host over the navigator, and a button that opens `open`.
Future<Notices> _pumpHosted(
  WidgetTester tester, {
  required Future<void> Function(BuildContext) open,
  Size size = const Size(1440, 900),
}) async {
  tester.view
    ..physicalSize = size
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final notices = Notices();
  addTearDown(notices.dispose);
  final importing = ValueNotifier<(int, int)?>(null);
  addTearDown(importing.dispose);
  await tester.pumpWidget(
    MaterialApp(
      builder: (context, child) =>
          NoticeHost(notices: notices, importing: importing, child: child!),
      home: Material(
        child: Builder(
          builder: (context) =>
              TextButton(onPressed: () => open(context), child: const Text('Open')),
        ),
      ),
    ),
  );
  return notices;
}

void main() {
  testWidgets('an action under the words lines up with them', (tester) async {
    final notices = await _pump(tester, size: const Size(390, 844));
    const words = 'Moved Roadmap to the Bin. Grace Hopper can no longer open it.';
    notices.say(words, actionLabel: 'Undo', action: () async {});
    await tester.pumpAndSettle();
    final said = tester.getRect(find.text(words));
    final undo = tester.getRect(find.text('Undo'));
    expect(undo.top, greaterThanOrEqualTo(said.bottom));
    expect(undo.left, said.left);
    // Past its time on screen.
    await tester.pump(const Duration(seconds: 9));
    await tester.pumpAndSettle();
  });

  group('over a dialog', () {
    testWidgets('an Undo raised inside it can be tapped, and the dialog keeps its focus', (
      tester,
    ) async {
      var undone = 0;
      var tapped = 0;
      final notices = await _pumpHosted(
        tester,
        open: (context) => showPanel<void>(
          context,
          (_) => PanelCard(
            label: 'Test panel',
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                const TextField(autofocus: true, key: Key('field')),
                TextButton(onPressed: () => tapped++, child: const Text('Inside')),
              ],
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      final focused = FocusManager.instance.primaryFocus;
      expect(focused, isNotNull);

      notices.say('Removed Alan.', actionLabel: 'Undo', action: () async => undone++);
      await tester.pumpAndSettle();
      expect(find.text('Removed Alan.'), findsOneWidget);
      expect(FocusManager.instance.primaryFocus, focused);

      await tester.tap(find.text('Undo'));
      await tester.pumpAndSettle();
      expect(undone, 1);
      expect(find.text('Removed Alan.'), findsNothing);
      expect(find.text('Inside'), findsOneWidget);
      expect(FocusManager.instance.primaryFocus, focused);

      // The rest of the dialog takes taps while a notice shows.
      notices.say('Again.', actionLabel: 'Undo', action: () async {});
      await tester.pumpAndSettle();
      await tester.tap(find.text('Inside'));
      expect(tapped, 1);
      // Ends the notice's clock, which the test would otherwise leave running.
      notices.dispose();
    });

    testWidgets('a tap on the backdrop beside the notice still closes the dialog', (tester) async {
      final notices = await _pumpHosted(
        tester,
        open: (context) => showPanel<void>(
          context,
          (_) => const PanelCard(label: 'Test panel', child: SizedBox(height: 80)),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      notices.say('Copied the page.');
      await tester.pumpAndSettle();

      await tester.tapAt(const Offset(20, 20));
      await tester.pumpAndSettle();
      expect(find.byType(PanelCard), findsNothing);
      expect(find.text('Copied the page.'), findsOneWidget);
      notices.dispose();
    });

    testWidgets('on a phone, it rises above a sheet and its button', (tester) async {
      final notices = await _pumpHosted(
        tester,
        size: const Size(390, 844),
        open: (context) => showSheet<void>(
          context,
          (_) => SizedBox(
            key: const Key('sheet'),
            height: 300,
            child: Align(
              alignment: Alignment.bottomCenter,
              child: TextButton(onPressed: () {}, child: const Text('Save')),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      notices.say('Copied the page.');
      await tester.pumpAndSettle();

      final sheetTop = tester.getTopLeft(find.byKey(const Key('sheet'))).dy;
      final notice = tester.getRect(find.text('Copied the page.'));
      expect(notice.bottom, lessThan(sheetTop));
      notices.dispose();
    });

    testWidgets('on a phone, it rises above a full-screen panel’s foot', (tester) async {
      final notices = await _pumpHosted(
        tester,
        size: const Size(390, 844),
        open: (context) => showPanel<void>(
          context,
          (_) => PanelCard(
            label: 'Test panel',
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [PanelFooter(action: 'Save', onAction: () {})],
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      notices.say('Copied the page.');
      await tester.pumpAndSettle();

      // The notice clears the foot room a full-screen panel keeps for its buttons.
      final notice = tester.getRect(find.text('Copied the page.'));
      expect(844 - notice.bottom, greaterThan(touchTarget + 2 * Space.lg));
      notices.dispose();
    });
  });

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

      await tester.tap(find.byIcon(AppIcons.close));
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
