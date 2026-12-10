// Where a page shows: Back and Forward through a tab's pages (Alt+←/→ and the mouse's back
// and forward buttons), the sidebar unfolding to the page that opened, and one name for a
// page in its row, its tab and its title.
import 'dart:async';

import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Finder _row(String title) => find.descendant(of: find.byType(Sidebar), matching: find.text(title));

Future<void> _alt(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
  await tester.sendKeyEvent(key);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
  await tester.pumpAndSettle();
}

Future<void> _mouseButton(WidgetTester tester, int button) async {
  final press = await tester.startGesture(
    const Offset(900, 450),
    kind: PointerDeviceKind.mouse,
    buttons: button,
  );
  await press.up();
  await tester.pumpAndSettle();
}

// Opens Journal, then Reading list, from the sidebar.
Future<TabsState> _twoPages(WidgetTester tester) async {
  await pumpShell(tester);
  await tester.tap(_row('Journal'));
  await tester.pumpAndSettle();
  await tester.tap(_row('Reading list'));
  await tester.pumpAndSettle();
  return shellWorkspace(tester).tabs;
}

void main() {
  group('Back and Forward', () {
    testWidgets('Alt+← and Alt+→ go back and forward through the tab’s pages', (tester) async {
      final tabs = await _twoPages(tester);
      expect(tabs.currentPath.value, 'Reading list.md');

      await _alt(tester, LogicalKeyboardKey.arrowLeft);
      expect(tabs.currentPath.value, 'Journal.md');
      await _alt(tester, LogicalKeyboardKey.arrowRight);
      expect(tabs.currentPath.value, 'Reading list.md');
    });

    testWidgets('Back from the first page returns to the New tab, and then does nothing', (
      tester,
    ) async {
      final tabs = await _twoPages(tester);
      await _alt(tester, LogicalKeyboardKey.arrowLeft);
      await _alt(tester, LogicalKeyboardKey.arrowLeft);
      expect(tabs.current.value, isA<NewTabTarget>());
      await _alt(tester, LogicalKeyboardKey.arrowLeft);
      expect(tabs.current.value, isA<NewTabTarget>());
      expect(tester.takeException(), isNull);
    });

    testWidgets('the mouse’s back and forward buttons do the same', (tester) async {
      final tabs = await _twoPages(tester);
      await _mouseButton(tester, kBackMouseButton);
      expect(tabs.currentPath.value, 'Journal.md');
      await _mouseButton(tester, kForwardMouseButton);
      expect(tabs.currentPath.value, 'Reading list.md');
    });

    testWidgets('the ordinary buttons do not go back', (tester) async {
      final tabs = await _twoPages(tester);
      await _mouseButton(tester, kPrimaryButton);
      await _mouseButton(tester, kSecondaryButton);
      expect(tabs.currentPath.value, 'Reading list.md');
    });

    testWidgets('a page opened after going back drops what was ahead', (tester) async {
      final tabs = await _twoPages(tester);
      await _alt(tester, LogicalKeyboardKey.arrowLeft);
      await tester.tap(_row('Projects'));
      await tester.pumpAndSettle();
      expect(tabs.currentPath.value, 'Projects.md');
      await _alt(tester, LogicalKeyboardKey.arrowRight);
      expect(tabs.currentPath.value, 'Projects.md');
      await _alt(tester, LogicalKeyboardKey.arrowLeft);
      expect(tabs.currentPath.value, 'Journal.md');
    });

    testWidgets('a newer open wins over a Back still reading its page', (tester) async {
      final tabs = await _twoPages(tester);
      final workspace = shellWorkspace(tester);
      unawaited(workspace.goBack());
      await workspace.openPage('Projects.md', 'Projects');
      await tester.pumpAndSettle();
      expect(tabs.currentPath.value, 'Projects.md');
    });
  });

  group('the page list shows where the page is', () {
    testWidgets('a page opened by a link unfolds the pages holding it', (tester) async {
      await pumpShell(tester);
      expect(_row('Native app'), findsNothing);

      await shellWorkspace(tester).openPage('Projects/Native app.md', 'Native app');
      await tester.pumpAndSettle();

      expect(_row('Native app'), findsOneWidget);
      expect(_row('Projects'), findsOneWidget);
    });

    testWidgets('switching to a tab unfolds its page too', (tester) async {
      await pumpShell(tester);
      final tabs = shellWorkspace(tester).tabs;
      tabs.open(const PageTarget('Projects/Editor spike.md', 'Editor spike'));
      tabs.open(const PageTarget('Journal.md', 'Journal'));
      await tester.pumpAndSettle();
      expect(_row('Editor spike'), findsOneWidget);

      // Folded by hand, it unfolds again when its tab is shown again.
      shellWorkspace(tester).sidebar.toggle('Projects');
      await tester.pumpAndSettle();
      expect(_row('Editor spike'), findsNothing);
      tabs.step(-1);
      await tester.pumpAndSettle();
      expect(_row('Editor spike'), findsOneWidget);
    });

    testWidgets('a page left folded by hand stays folded while it stays open', (tester) async {
      await pumpShell(tester);
      await shellWorkspace(tester).openPage('Projects/Native app.md', 'Native app');
      await tester.pumpAndSettle();
      shellWorkspace(tester).sidebar.toggle('Projects');
      await tester.pumpAndSettle();
      expect(_row('Native app'), findsNothing);
    });

    testWidgets('a page opened below the list’s end scrolls its row into view', (tester) async {
      final backend = FakeBackend();
      backend.pages['local']!.addAll({
        for (var at = 0; at < 60; at++) 'Note ${at.toString().padLeft(2, '0')}.md': 'Note $at',
        'Zoo.md': 'Zoo',
        'Zoo/Penguins.md': 'Penguins',
      });
      await pumpShell(tester, backend: backend);
      expect(_row('Penguins'), findsNothing);

      await shellWorkspace(tester).openPage('Zoo/Penguins.md', 'Penguins');
      await tester.pumpAndSettle();

      final list = tester.getRect(
        find.descendant(of: find.byType(Sidebar), matching: find.byType(CustomScrollView)),
      );
      final row = tester.getRect(_row('Penguins'));
      expect(row.top, greaterThanOrEqualTo(list.top));
      expect(row.bottom, lessThanOrEqualTo(list.bottom));
    });
  });

  group('one name for a page', () {
    testWidgets('a page opened under its file name shows its listed name in its tab', (
      tester,
    ) async {
      await pumpShell(tester);
      await shellWorkspace(tester).openPage('Journal.md', 'journal');
      await tester.pumpAndSettle();

      expect(shellWorkspace(tester).tabs.current.value, const PageTarget('Journal.md', 'Journal'));
      final strip = find.byType(TabStrip);
      expect(find.descendant(of: strip, matching: find.text('Journal')), findsOneWidget);
      expect(find.descendant(of: strip, matching: find.text('journal')), findsNothing);
    });

    testWidgets('a page the list does not have yet keeps the name it was opened with', (
      tester,
    ) async {
      final backend = FakeBackend();
      await pumpShell(tester, backend: backend);
      await shellWorkspace(tester).openPage('Fresh.md', 'Fresh');
      await tester.pumpAndSettle();
      expect(shellWorkspace(tester).tabs.current.value, const PageTarget('Fresh.md', 'Fresh'));
    });
  });
}
