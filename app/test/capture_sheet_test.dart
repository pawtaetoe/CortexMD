// Quick capture on the phone, under New in the middle of the bottom bar: a line saved to today's inbox page, which then opens; Save off until something
// is typed and saying Saving… meanwhile; a failure kept in the sheet with the text; off in a
// read-only vault; and typing rebuilding only Save.
import 'dart:async';

import 'package:cortexmd/src/editor/widgets/threads_panel.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/state/workspace.dart' show readOnlyVaultHint;
import 'package:cortexmd/src/ui/phone/bottom_nav.dart';
import 'package:cortexmd/src/ui/phone/capture_sheet.dart';
import 'package:cortexmd/src/ui/phone/phone_shell.dart';
import 'package:cortexmd/src/ui/kit/motion.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart' show Palette;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _phone = Size(390, 844);

Finder get _new => find.byType(NewButton);
Finder get _bar => find.byType(BottomNav);

// New, then Quick capture in what it offers.
Future<void> _pressCapture(WidgetTester tester) async {
  await tester.tap(_new);
  await tester.pumpAndSettle();
  await tester.tap(find.text('Quick capture'));
}

Finder get _field =>
    find.descendant(of: find.byType(CaptureSheet), matching: find.byType(TextField));

Finder get _save => find.byType(SaveCaptureButton);

Future<void> _type(WidgetTester tester, String text) async {
  await tester.enterText(_field, text);
  await tester.pump();
}

Future<FakeBackend> _openSheet(WidgetTester tester) async {
  final backend = FakeBackend();
  await pumpShell(tester, backend: backend, size: _phone);
  await _pressCapture(tester);
  await tester.pumpAndSettle();
  return backend;
}

void main() {
  testWidgets('New is in the middle of the bar, a finger tall, and is not one of its places', (
    tester,
  ) async {
    await pumpShell(tester, size: _phone);
    expect(find.descendant(of: _bar, matching: _new), findsOneWidget);
    expect(find.byType(NavItem), findsNWidgets(4));
    final button = tester.getRect(_new);
    expect(button.center.dx, closeTo(_phone.width / 2, 1));
    expect(button.height, greaterThanOrEqualTo(48));
    expect(button.width, greaterThanOrEqualTo(48));
  });

  testWidgets('New makes a page at once, with a quick capture beside it', (tester) async {
    final backend = await pumpShell(tester, size: _phone);
    final before = backend.pages['local']!.length;
    await tester.tap(_new);
    await tester.pumpAndSettle();
    expect(find.text('Quick capture'), findsOneWidget);
    await tester.tap(find.text('New page'));
    await tester.pumpAndSettle();
    expect(backend.pages['local'], hasLength(before + 1));
    expect(find.byType(CaptureSheet), findsNothing);
  });

  testWidgets('the last comment scrolls clear of the bar', (tester) async {
    final backend = FakeBackend()
      ..reviews['Journal.md'] = 'review'
      ..threads['review'] = [
        for (var at = 1; at <= 12; at++)
          ReviewThread(
            id: 'c$at',
            title: '“Line $at.”',
            comments: [ThreadComment(id: 'm$at', writer: 'Agent', text: 'Shorter?')],
            onPage: true,
          ),
      ];
    await pumpShell(tester, backend: backend, size: _phone);
    shellWorkspace(tester).openPage('Journal.md', 'Journal');
    await tester.pumpAndSettle();
    await tester.tap(find.text('12 comments'));
    await tester.pumpAndSettle();
    final list = find.descendant(
      of: find.byType(ThreadsPanel),
      matching: find.byType(SingleChildScrollView),
    );
    await tester.fling(list, const Offset(0, -6000), 4000);
    await tester.pumpAndSettle();
    final last = find.byWidgetPredicate((each) => each is ThreadCard && each.thread.id == 'c12');
    expect(tester.getRect(last).bottom, lessThanOrEqualTo(tester.getRect(_bar).top));
  });

  testWidgets('at 200% text the bar covers none of the comments sheet', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final backend = FakeBackend()
      ..reviews['Journal.md'] = 'review'
      ..threads['review'] = [
        for (var at = 1; at <= 3; at++)
          ReviewThread(
            id: 'c$at',
            title: '“Line $at.”',
            change: const ProposedChange(old: 'Line', new_: 'A line'),
            comments: [ThreadComment(id: 'm$at', writer: 'Agent', text: 'Shorter?')],
            onPage: true,
          ),
      ];
    await pumpShell(tester, backend: backend, size: _phone);
    shellWorkspace(tester).openPage('Journal.md', 'Journal');
    await tester.pumpAndSettle();
    await tester.tap(find.text('3 comments'));
    await tester.pumpAndSettle();
    final list = find.descendant(
      of: find.byType(ThreadsPanel),
      matching: find.byType(SingleChildScrollView),
    );
    // Nothing the list can show, at any scroll, lies under the bar.
    expect(tester.getRect(list).bottom, lessThanOrEqualTo(tester.getRect(_bar).top));
    expect(find.text('Accept change'), findsWidgets);
  });

  testWidgets('the bar sinks out as the keyboard comes, and rises as it goes', (tester) async {
    await pumpShell(tester, size: _phone);
    final rest = tester.getTopLeft(find.byType(BottomNav)).dy;
    tester.view.viewInsets = FakeViewPadding(bottom: _phone.height / 3);
    addTearDown(tester.view.resetViewInsets);
    await tester.pump();
    await tester.pump(Motion.view ~/ 2);
    // Part way: still there, lower than at rest.
    expect(find.byType(BottomNav), findsOneWidget);
    expect(tester.getTopLeft(find.byType(BottomNav)).dy, greaterThan(rest));
    await tester.pumpAndSettle();
    expect(find.byType(BottomNav), findsNothing);

    tester.view.resetViewInsets();
    await tester.pump();
    await tester.pump(Motion.view ~/ 2);
    expect(find.byType(BottomNav), findsOneWidget);
    expect(tester.getTopLeft(find.byType(BottomNav)).dy, greaterThan(rest));
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(find.byType(BottomNav)).dy, rest);
  });

  testWidgets('a line goes to today’s inbox page, which opens', (tester) async {
    final backend = await _openSheet(tester);
    expect(find.text('Quick capture'), findsOneWidget);
    expect(find.text('Adds a line to today’s page.'), findsOneWidget);
    expect(find.text('What to capture'), findsOneWidget);
    // The field takes the keyboard at once.
    final focused = FocusManager.instance.primaryFocus?.context;
    expect(focused?.findAncestorWidgetOfExactType<CaptureSheet>(), isNotNull);

    await _type(tester, 'Call the plumber');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(backend.captures, ['Call the plumber']);
    expect(find.byType(CaptureSheet), findsNothing);
    expect(shellWorkspace(tester).tabs.currentPath.value, 'Inbox/2026-12-08.md');
  });

  testWidgets('Enter saves too', (tester) async {
    final backend = await _openSheet(tester);
    await _type(tester, 'Buy milk');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(backend.captures, ['Buy milk']);
  });

  testWidgets('Save is off until something is typed', (tester) async {
    final backend = await _openSheet(tester);
    expect(tester.widget<SaveCaptureButton>(_save).onPressed, isNull);
    await _type(tester, '   ');
    expect(tester.widget<SaveCaptureButton>(_save).onPressed, isNull);
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(backend.captures, isEmpty);
    expect(find.byType(CaptureSheet), findsOneWidget);
    await _type(tester, 'An idea');
    expect(tester.widget<SaveCaptureButton>(_save).onPressed, isNotNull);
  });

  testWidgets('it says Saving… while the line goes in', (tester) async {
    final backend = FakeBackend()..captureGate = Completer<void>();
    await pumpShell(tester, backend: backend, size: _phone);
    await _pressCapture(tester);
    await tester.pumpAndSettle();
    await _type(tester, 'Call the plumber');
    await tester.tap(find.text('Save'));
    await tester.pump();
    expect(find.text('Saving…'), findsOneWidget);
    expect(tester.widget<SaveCaptureButton>(_save).saving, isTrue);
    backend.captureGate!.complete();
    await tester.pumpAndSettle();
    expect(find.byType(CaptureSheet), findsNothing);
  });

  testWidgets('a failure shows in the sheet and keeps the text', (tester) async {
    final backend = await _openSheet(tester);
    backend.captureFails = 'The disk is full.';
    await _type(tester, 'Call the plumber');
    final saveAt = tester.getCenter(_save);
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.byType(CaptureSheet), findsOneWidget);
    expect(find.textContaining('The disk is full.'), findsOneWidget);
    expect(find.text('Call the plumber'), findsOneWidget);
    // The fixed slot keeps the buttons where they were.
    expect(tester.getCenter(_save), saveAt);

    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(backend.captures, ['Call the plumber']);
    expect(find.byType(CaptureSheet), findsNothing);
  });

  for (final (size, scale) in const [
    (Size(740, 360), 1.0),
    (Size(740, 360), 2.0),
    (Size(667, 375), 1.3),
  ]) {
    testWidgets('sideways at $size and ${scale}x, a refusal and Save show over the keyboard', (
      tester,
    ) async {
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final backend = FakeBackend()..captureFails = 'The disk is full.';
      await pumpShell(tester, backend: backend, size: size);
      await _pressCapture(tester);
      tester.view.viewInsets = const FakeViewPadding(bottom: 180);
      await tester.pumpAndSettle();
      await _type(tester, 'Call the plumber');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();

      final reason = tester.getRect(find.textContaining('The disk is full.'));
      expect(reason.top, greaterThanOrEqualTo(0));
      expect(reason.bottom, lessThanOrEqualTo(size.height - 180));

      // Beside the reason at once at the normal size, a scroll away at larger ones.
      if (scale == 1) expect(find.text('Save').hitTestable(), findsOneWidget);
      await tester.ensureVisible(find.text('Save'));
      await tester.pumpAndSettle();
      expect(tester.getRect(_save).bottom, lessThanOrEqualTo(size.height - 180));
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(backend.captures, ['Call the plumber']);
    });
  }

  testWidgets('Cancel closes it with nothing saved', (tester) async {
    final backend = await _openSheet(tester);
    await _type(tester, 'Not this');
    await tester.tap(find.text('Cancel'));
    await discardTyped(tester);
    await tester.pumpAndSettle();
    expect(find.byType(CaptureSheet), findsNothing);
    expect(backend.captures, isEmpty);
  });

  testWidgets('in a read-only vault New is faint, and a press says why', (tester) async {
    await pumpShell(tester, size: _phone);
    shellWorkspace(tester).vaultReadOnly.value = true;
    await tester.pump();
    expect(tester.widget<NewButton>(_new).readOnly, isTrue);
    final icon = find.descendant(of: _new, matching: find.byType(Icon));
    expect(tester.widget<Icon>(icon).color, Palette.light.faint);
    expect(find.text(readOnlyVaultHint), findsNothing);
    await tester.tap(_new);
    await tester.pumpAndSettle();
    expect(find.text('Quick capture'), findsNothing);
    expect(find.text(readOnlyVaultHint), findsOneWidget);
  });

  group('dragging the sheet', () {
    double top(WidgetTester tester) => tester.getTopLeft(find.byType(CaptureSheet)).dy;

    testWidgets('a short slow drag springs back open once let go', (tester) async {
      await _openSheet(tester);
      final open = top(tester);

      await tester.timedDrag(find.text('Quick capture'), const Offset(0, 80), Durations.long4);
      await tester.pump(const Duration(milliseconds: 16));

      expect(top(tester), greaterThan(open + 1));

      await tester.pumpAndSettle();

      expect(top(tester), closeTo(open, 0.5));
    });

    testWidgets('a flick down keeps going and closes it', (tester) async {
      await _openSheet(tester);

      await tester.fling(find.text('Quick capture'), const Offset(0, 120), 1500);
      await tester.pump();
      final letGo = top(tester);
      await tester.pump(const Duration(milliseconds: 16));

      // On at about the flick's speed, 1500 pixels a second, not from a standstill.
      expect(top(tester), greaterThan(letGo + 15));

      await tester.pumpAndSettle();

      expect(find.byType(CaptureSheet), findsNothing);
    });

    testWidgets('a finger catches it while it opens, and it stays with the finger', (tester) async {
      await pumpShell(tester, size: _phone);
      unawaited(showCaptureSheet(tester.element(_bar), shellWorkspace(tester)));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 40));
      await tester.pump(const Duration(milliseconds: 40));

      final finger = await tester.startGesture(tester.getCenter(find.text('Quick capture')));
      await finger.moveBy(const Offset(0, 30));
      await finger.moveBy(const Offset(0, 10));
      await tester.pump();
      final held = top(tester);
      await tester.pump(const Duration(milliseconds: 100));

      expect(top(tester), held);

      await finger.up();
      await tester.pumpAndSettle();
    });
  });

  group('render scope', () {
    testWidgets('typing rebuilds Save alone', (tester) async {
      await _openSheet(tester);
      await _type(tester, 'C');
      final counts = BuildCounts()..start();
      await _type(tester, 'Ca');
      expect(counts.of(SaveCaptureButton), 1);
      expect(counts.of(CaptureSheet), 0);
      expect(counts.of(NavItem), 0);
      expect(counts.of(MainArea), 0);
      expect(counts.of(Sidebar), 0);
      expect(counts.of(PhoneShell), 0);
    });

    testWidgets('opening the sheet rebuilds no place or view', (tester) async {
      await pumpShell(tester, size: _phone);
      final counts = BuildCounts()..start();
      await _pressCapture(tester);
      await tester.pumpAndSettle();
      expect(counts.of(NavItem), 0);
      expect(counts.of(MainArea), 0);
      expect(counts.of(Sidebar), 0);
      expect(counts.of(PhoneShell), 0);
    });
  });
}
