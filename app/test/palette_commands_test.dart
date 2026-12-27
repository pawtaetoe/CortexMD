// The palette's commands for making and changing things, and the shortcuts people can see:
// Ctrl+N, the key hints at the right of a row, and the sidebar search naming Ctrl+K.
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/ui/kit/key_cap.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:cortexmd/src/ui/share/share_dialog.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'shell_test.dart' show openPalette, press;
import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Future<void> _command(WidgetTester tester, String query, String label) async {
  await openPalette(tester);
  await tester.enterText(find.byType(CommandPalette), query);
  await tester.pumpAndSettle();
  await tester.tap(find.text(label));
  await tester.pumpAndSettle();
}

Finder _inPalette(Finder finder) =>
    find.descendant(of: find.byType(CommandPalette), matching: finder);

void main() {
  group('Ctrl+N', () {
    testWidgets('makes a page, the cursor in its title', (tester) async {
      final backend = await pumpShell(tester);
      await press(tester, LogicalKeyboardKey.keyN);

      expect(backend.created, 1);
      final title = tester.widget<EditableText>(
        find.byWidgetPredicate(
          (widget) => widget is EditableText && widget.controller.text == 'Untitled',
        ),
      );
      expect(title.focusNode.hasFocus, isTrue);
    });

    testWidgets('works with the caret in a page’s text too', (tester) async {
      final backend = await pumpShell(tester);
      await tester.tap(find.text('Journal'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Body of Journal.'));
      await tester.pumpAndSettle();
      await press(tester, LogicalKeyboardKey.keyN);

      expect(backend.created, 1);
    });

    testWidgets('is shown on New page in the palette and on Blank page in its menu', (
      tester,
    ) async {
      await pumpShell(
        tester,
        backend: FakeBackend()..pages['local']!['templates/Daily.md'] = 'Daily',
      );
      await openPalette(tester);
      expect(_inPalette(find.widgetWithText(KeyCap, 'Ctrl+N')), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();

      await tester.tap(
        find.descendant(
          of: find.byType(Sidebar),
          matching: find.bySemanticsLabel('New page from a template'),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.widgetWithText(KeyCap, 'Ctrl+N'), findsOneWidget);
    });
  });

  testWidgets('the sidebar search names Ctrl+K, and a phone’s does not', (tester) async {
    await pumpShell(tester);
    expect(find.widgetWithText(TextField, 'Search pages · Ctrl+K'), findsOneWidget);

    await pumpShell(tester, size: const Size(390, 844));
    expect(find.widgetWithText(TextField, 'Search pages · Ctrl+K'), findsNothing);
  });

  group('New task and New event', () {
    testWidgets('New task opens the task dialog, and adding says where it went', (tester) async {
      await pumpShell(tester);
      await _command(tester, 'task', 'New task');

      expect(find.text('Add task'), findsOneWidget);
      await tester.enterText(find.byType(TextField).last, 'Buy milk');
      await tester.tap(find.text('Add task'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Added the task to'), findsOneWidget);
    });

    testWidgets('New event opens the event dialog', (tester) async {
      await pumpShell(tester);
      await _command(tester, 'event', 'New event');
      expect(find.text('Make event'), findsOneWidget);
    });

    testWidgets('neither is offered in a vault opened read-only', (tester) async {
      await pumpShell(tester, backend: FakeBackend()..readOnly = true);
      await openPalette(tester);
      await tester.enterText(find.byType(CommandPalette), 'new');
      await tester.pumpAndSettle();
      expect(find.text('New task'), findsNothing);
      expect(find.text('New event'), findsNothing);
      expect(_inPalette(find.text('New page')), findsOneWidget);
    });
  });

  group('the open page', () {
    testWidgets('none of its commands show without one open', (tester) async {
      await pumpShell(tester);
      await openPalette(tester);
      for (final label in ['Rename page', 'Duplicate page', 'Move page to Bin', 'Share…']) {
        expect(find.text(label), findsNothing, reason: label);
      }
    });

    testWidgets('Rename puts the cursor in the title', (tester) async {
      await pumpShell(tester);
      await tester.tap(find.text('Journal'));
      await tester.pumpAndSettle();
      await _command(tester, 'rename', 'Rename page');

      final title = tester.widget<EditableText>(
        find.byWidgetPredicate(
          (widget) => widget is EditableText && widget.controller.text == 'Journal',
        ),
      );
      expect(title.focusNode.hasFocus, isTrue);
    });

    testWidgets('Duplicate makes a copy and opens it', (tester) async {
      final backend = await pumpShell(tester);
      await tester.tap(find.text('Journal'));
      await tester.pumpAndSettle();
      await _command(tester, 'duplicate', 'Duplicate page');

      expect(backend.pages['local']!, contains('Journal-copy.md'));
    });

    testWidgets('Move to Bin bins the page, with Undo in the notice', (tester) async {
      final backend = await pumpShell(tester);
      await tester.tap(find.text('Journal'));
      await tester.pumpAndSettle();
      await _command(tester, 'bin', 'Move page to Bin');

      expect(backend.pages['local']!, isNot(contains('Journal.md')));
      expect(find.text('Undo'), findsOneWidget);
    });

    testDesktop('Share opens the share dialog on a Server page', (tester) async {
      await pumpShell(tester, backend: FakeBackend(paired: true));
      await tester.tap(find.text('Team notes'));
      await tester.pumpAndSettle();
      await _command(tester, 'share', 'Share…');
      expect(find.byType(ShareDialog), findsOneWidget);
    });

    testDesktop('Share offers to move a page of This device, as its menu does', (tester) async {
      final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
      await tester.tap(find.text('Journal'));
      await tester.pumpAndSettle();
      await _command(tester, 'share', 'Share…');
      expect(find.byType(ShareDialog), findsNothing);
      expect(find.text('Move this page to Synced to share it?'), findsOneWidget);
      await tester.tap(find.text('Move to Synced'));
      await tester.pumpAndSettle();
      expect(backend.pages['server'], contains('server:Journal.md'));
    });

    testWidgets('a read-only vault’s page has no Share, as it can’t move', (tester) async {
      await pumpShell(tester, backend: FakeBackend()..readOnly = true);
      await tester.tap(find.text('Journal'));
      await tester.pumpAndSettle();
      await openPalette(tester);
      await tester.enterText(find.byType(CommandPalette), 'share');
      await tester.pumpAndSettle();
      expect(find.text('Share…'), findsNothing);
    });

    testWidgets('a page shared with me offers no Rename, Duplicate or Move to Bin', (tester) async {
      final backend = FakeBackend(paired: true)
        ..sharedRoots['shared:plan'] = false
        ..pages['shared:plan'] = {'shared:plan:Plan.md': 'Plan'};
      await pumpShell(tester, backend: backend);
      await shellWorkspaceOpen(tester, 'shared:plan:Plan.md', 'Plan');
      await openPalette(tester);
      await tester.enterText(find.byType(CommandPalette), 'page');
      await tester.pumpAndSettle();

      for (final label in ['Rename page', 'Duplicate page', 'Move page to Bin']) {
        expect(find.text(label), findsNothing, reason: label);
      }
    });
  });

  group('the theme', () {
    testWidgets('Use dark theme switches at once, and is then not offered', (tester) async {
      await pumpShell(tester);
      await _command(tester, 'theme', 'Use dark theme');
      expect(shellWorkspace(tester).appearance.theme.value, ThemeChoice.dark);
      expect(Palette.of(tester.element(find.text('Settings'))), same(Palette.dark));

      await openPalette(tester);
      await tester.enterText(find.byType(CommandPalette), 'theme');
      await tester.pumpAndSettle();
      expect(find.text('Use dark theme'), findsNothing);
      expect(find.text('Use light theme'), findsOneWidget);
    });
  });
}

Future<void> shellWorkspaceOpen(WidgetTester tester, String path, String title) async {
  await shellWorkspace(tester).openPage(path, title);
  await tester.pumpAndSettle();
}
