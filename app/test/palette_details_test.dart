// Palette details (docs/03 §4 item 6): the open page's other views as commands, Enter before
// the search answers running the top result once it does, the pointer moving the highlight,
// and Recent, Pages and Commands headings.
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/state/palette_state.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

String? _title(PaletteItem? item) => switch (item) {
  PageItem(:final title) => title,
  CommandItem(:final command) => command.label,
  null => null,
};

PaletteState _palette(FakeBackend backend, {List<String>? ran}) => PaletteState(
  backend,
  commands: () => [PaletteCommand('settings', 'Open Settings', () async => ran?.add('settings'))],
  recents: () => const [],
  placeOf: (_) => '',
);

Finder _inPalette(Finder finder) =>
    find.descendant(of: find.byType(CommandPalette), matching: finder);

Future<void> _openPalette(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pumpAndSettle();
}

Future<void> _openJournal(WidgetTester tester) async {
  await tester.tap(find.descendant(of: find.byType(Sidebar), matching: find.text('Journal')));
  await tester.pumpAndSettle();
}

void main() {
  group('Enter before the search answers', () {
    test('runs the top page once the pages arrive', () async {
      final state = _palette(FakeBackend());
      final chosen = <String?>[];
      final searching = state.search('reading');
      state.choose((item) => chosen.add(_title(item)));
      expect(chosen, isEmpty);
      await searching;
      expect(chosen, ['Reading list']);
    });

    test('runs a selected command at once, as commands match the text typed', () async {
      final state = _palette(FakeBackend());
      await state.search('settings');
      final chosen = <String?>[];
      final searching = state.search('settings ');
      state.choose((item) => chosen.add(_title(item)));
      expect(chosen, ['Open Settings']);
      await searching;
      expect(chosen, ['Open Settings']);
    });

    test('is forgotten when more is typed before the answer', () async {
      final state = _palette(FakeBackend());
      final chosen = <String?>[];
      final first = state.search('reading');
      state.choose((item) => chosen.add(_title(item)));
      final second = state.search('journal');
      await Future.wait([first, second]);
      expect(chosen, isEmpty);
      expect(_title(state.chosen), 'Journal');
    });

    test('runs nothing when the answer is empty', () async {
      final state = _palette(FakeBackend());
      final chosen = <String?>[];
      final searching = state.search('nothing like this');
      state.choose((item) => chosen.add(_title(item)));
      await searching;
      expect(chosen, isEmpty);
    });

    test('runs nothing once the palette is closed', () async {
      final state = _palette(FakeBackend());
      state.show();
      final chosen = <String?>[];
      final searching = state.search('reading');
      state.choose((item) => chosen.add(_title(item)));
      state.hide();
      await searching;
      expect(chosen, isEmpty);
    });

    testWidgets('typing then Enter at once opens the page found', (tester) async {
      await pumpShell(tester);
      await _openPalette(tester);
      // No pump between typing and Enter, so the search hasn't answered.
      await tester.enterText(_inPalette(find.byType(TextField)), 'reading');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(find.byType(CommandPalette), findsNothing);
      expect(find.text('Body of Reading list.'), findsOneWidget);
    });
  });

  group('views as commands', () {
    testWidgets('the open page offers its other views, and one shows it so', (tester) async {
      await pumpShell(tester);
      await _openJournal(tester);
      final workspace = shellWorkspace(tester);
      final labels = [for (final command in workspace.palette.commands()) command.label];
      expect(labels, containsAll(['Show as table', 'Show as kanban']));
      // It shows as a document already.
      expect(labels, isNot(contains('Show as document')));

      await _openPalette(tester);
      await tester.enterText(_inPalette(find.byType(TextField)), 'kanban');
      await tester.pumpAndSettle();
      expect(
        _inPalette(find.text('Show the pages inside this one as a board by status')),
        findsOneWidget,
      );
      await tester.tap(_inPalette(find.text('Show as kanban')));
      await tester.pumpAndSettle();
      expect(workspace.views.of('Journal.md').value, PageMode.kanban);
      expect([
        for (final command in workspace.palette.commands()) command.label,
      ], containsAll(['Show as document', 'Show as table']));
    });

    testWidgets('with no page open there are none', (tester) async {
      await pumpShell(tester);
      final ids = [for (final command in shellWorkspace(tester).palette.commands()) command.id];
      expect(ids.where((id) => id.startsWith('view-')), isEmpty);
    });
  });

  group('Request agent review', () {
    testWidgets('the open page offers both, with their hints, and one copies its prompt', (
      tester,
    ) async {
      String? copied;
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') copied = (call.arguments as Map)['text'] as String?;
        return null;
      });
      addTearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));
      final backend = await pumpShell(tester);
      await _openJournal(tester);
      final labels = [
        for (final command in shellWorkspace(tester).palette.commands()) command.label,
      ];
      expect(
        labels,
        containsAll([
          'Request agent review: comments only',
          'Request agent review: comments and changes',
        ]),
      );

      await _openPalette(tester);
      await tester.enterText(_inPalette(find.byType(TextField)), 'feedback');
      await tester.pumpAndSettle();
      expect(
        _inPalette(find.text('Copy a prompt asking your agent to comment on this page')),
        findsOneWidget,
      );
      expect(
        _inPalette(find.text('Copy a prompt asking your agent to comment and propose changes')),
        findsOneWidget,
      );
      await tester.tap(_inPalette(find.text('Request agent review: comments and changes')));
      await tester.pump(const Duration(seconds: 1));
      await tester.pumpAndSettle();
      expect(
        copied,
        contains('page “Journal” (Journal.md) with the kb_review_note tool, mode suggest.'),
      );
      expect(find.text('Copied the review prompt for your agent.'), findsOneWidget);
      expect(backend.savedFrontmatter.last, contains('"review_mode":"suggest"'));
    });

    testWidgets('"edit" finds only the one that proposes changes', (tester) async {
      await pumpShell(tester);
      await _openJournal(tester);
      await _openPalette(tester);
      await tester.enterText(_inPalette(find.byType(TextField)), 'edit');
      await tester.pumpAndSettle();
      expect(_inPalette(find.text('Request agent review: comments and changes')), findsOneWidget);
      expect(_inPalette(find.text('Request agent review: comments only')), findsNothing);
    });

    testWidgets('with no page open there are none', (tester) async {
      await pumpShell(tester);
      final ids = [for (final command in shellWorkspace(tester).palette.commands()) command.id];
      expect(ids.where((id) => id.startsWith('review-')), isEmpty);
    });

    testWidgets('a page that can\'t change has none', (tester) async {
      await pumpShell(tester);
      shellWorkspace(tester).vaultReadOnly.value = true;
      await shellWorkspace(tester).refreshTrees();
      await _openJournal(tester);
      final ids = [for (final command in shellWorkspace(tester).palette.commands()) command.id];
      expect(ids.where((id) => id.startsWith('review-')), isEmpty);
    });
  });

  group('headings', () {
    testWidgets('recent pages and commands sit under their headings', (tester) async {
      await pumpShell(tester);
      await _openJournal(tester);
      await tester.tap(
        find.descendant(of: find.byType(Sidebar), matching: find.text('Reading list')),
      );
      await tester.pumpAndSettle();
      await _openPalette(tester);
      expect(_inPalette(find.text('Recent')), findsOneWidget);
      expect(_inPalette(find.text('Commands')), findsOneWidget);
      expect(_inPalette(find.text('Pages')), findsNothing);
      // Recent above its page, Commands above the first command.
      final recent = tester.getRect(_inPalette(find.text('Recent')));
      final journal = tester.getRect(_inPalette(find.text('Journal')));
      final commands = tester.getRect(_inPalette(find.text('Commands')));
      expect(recent.top, lessThan(journal.top));
      expect(commands.top, greaterThan(journal.top));
      expect(tester.getSemantics(_inPalette(find.text('Commands'))), isSemantics(isHeader: true));
    });

    testWidgets('pages found sit under Pages', (tester) async {
      await pumpShell(tester);
      await _openPalette(tester);
      await tester.enterText(_inPalette(find.byType(TextField)), 'journal');
      await tester.pumpAndSettle();
      expect(_inPalette(find.text('Pages')), findsOneWidget);
      expect(_inPalette(find.text('Recent')), findsNothing);
    });
  });

  group('pointer highlight', () {
    testWidgets('moving the pointer over a result highlights it for Enter', (tester) async {
      await pumpShell(tester);
      await _openPalette(tester);
      await tester.enterText(_inPalette(find.byType(TextField)), 'e');
      await tester.pumpAndSettle();
      final rows = find.byType(ResultRow);
      expect(tester.widget<ResultRow>(rows.first).selected, isTrue);

      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: tester.getCenter(rows.at(2)));
      await mouse.moveBy(const Offset(4, 0));
      await tester.pump();
      expect(tester.widget<ResultRow>(rows.first).selected, isFalse);
      expect(tester.widget<ResultRow>(rows.at(2)).selected, isTrue);
      final third = _title(tester.widget<ResultRow>(rows.at(2)).item);
      expect(_title(shellWorkspace(tester).palette.chosen), third);

      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(find.byType(CommandPalette), findsNothing);
    });

    testWidgets('a pointer move rebuilds the two rows it moves between and nothing else', (
      tester,
    ) async {
      await pumpShell(tester);
      await _openPalette(tester);
      await tester.enterText(_inPalette(find.byType(TextField)), 'e');
      await tester.pumpAndSettle();
      final rows = find.byType(ResultRow);
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: tester.getCenter(rows.at(1)));
      await tester.pump();

      final counts = BuildCounts()..start();
      await mouse.moveTo(tester.getCenter(rows.at(2)));
      await tester.pump();
      counts.stop();

      expect(counts.of(ResultRow), 2);
      expect(counts.of(CommandPalette), 0);
      expect(counts.of(Sidebar), 0);
      expect(counts.of(RowBody), 0);
      expect(counts.of(PageBody), 0);
    });
  });
}
