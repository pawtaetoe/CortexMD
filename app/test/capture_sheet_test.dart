// Quick capture on the phone's bottom bar: a line saved to today's inbox page, which then
// opens; Save off until something is typed and saying Saving… meanwhile; a failure kept in
// the sheet with the text; off in a read-only vault; and typing rebuilding only Save.
import 'dart:async';

import 'package:cortexmd/src/ui/phone/bottom_nav.dart';
import 'package:cortexmd/src/ui/phone/capture_sheet.dart';
import 'package:cortexmd/src/ui/phone/phone_shell.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _phone = Size(390, 844);

Finder get _captureItem =>
    find.descendant(of: find.byType(BottomNav), matching: find.byType(CaptureItem));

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
  await tester.tap(_captureItem);
  await tester.pumpAndSettle();
  return backend;
}

void main() {
  testWidgets('Capture sits between Search and Calendar, a finger tall', (tester) async {
    await pumpShell(tester, size: _phone);
    final search = tester.getCenter(find.bySemanticsLabel('Search').last);
    final capture = tester.getCenter(_captureItem);
    final calendar = tester.getCenter(
      find.descendant(of: find.byType(BottomNav), matching: find.bySemanticsLabel('Calendar')),
    );
    expect(search.dx < capture.dx && capture.dx < calendar.dx, isTrue);
    expect(tester.getSize(_captureItem).height, greaterThanOrEqualTo(48));
    expect(tester.getSize(_captureItem).width, greaterThanOrEqualTo(48));
  });

  testWidgets('a line goes to today’s inbox page, which opens', (tester) async {
    final backend = await _openSheet(tester);
    expect(find.text('Quick capture'), findsOneWidget);
    expect(find.text('Adds a line to today’s inbox page.'), findsOneWidget);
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
    await tester.tap(_captureItem);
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

  testWidgets('Cancel closes it with nothing saved', (tester) async {
    final backend = await _openSheet(tester);
    await _type(tester, 'Not this');
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(find.byType(CaptureSheet), findsNothing);
    expect(backend.captures, isEmpty);
  });

  testWidgets('in a read-only vault Capture is off and says why', (tester) async {
    await pumpShell(tester, size: _phone);
    shellWorkspace(tester).vaultReadOnly.value = true;
    await tester.pump();
    expect(tester.widget<CaptureItem>(_captureItem).onTap, isNull);
    expect(find.byType(Tooltip), findsWidgets);
    await tester.tap(_captureItem, warnIfMissed: false);
    await tester.pumpAndSettle();
    expect(find.byType(CaptureSheet), findsNothing);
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
      await tester.tap(_captureItem);
      await tester.pumpAndSettle();
      expect(counts.of(NavItem), 0);
      expect(counts.of(MainArea), 0);
      expect(counts.of(Sidebar), 0);
      expect(counts.of(PhoneShell), 0);
    });
  });
}
