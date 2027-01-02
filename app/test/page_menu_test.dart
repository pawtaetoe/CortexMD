// The page menu (docs/03 §4; the React app's PageMenu): one menu from the page's ⋯, a row's
// ⋯, a right-click or a long press, its entries by what the page allows, and each entry's
// action.
import 'dart:convert';

import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/history/history_sheet.dart';
import 'package:cortexmd/src/ui/page/move_picker.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _everything = [
  'Open in new tab',
  'Share…',
  'Pin to sidebar',
  'Duplicate',
  'Save as template',
  'Rename',
  'Add sub-page',
  'Move to…',
  'Move to Bin',
  // The strips: the layout, the notes' width, then the page's font and text size.
  'Layout',
  'Document',
  'Table',
  'Kanban',
  'Gallery',
  'List',
  'Calendar',
  'Page width',
  'S',
  'M',
  'L',
  'Font',
  'Sans',
  'Serif',
  'Mono',
  'Text size',
  'S',
  'M',
  'L',
  'More…',
];

const _writes = [
  'Duplicate',
  'Save as template',
  'Rename',
  'Add sub-page',
  'Move to…',
  'Move to Bin',
];

Finder _row(String title) => find.descendant(of: find.byType(Sidebar), matching: find.text(title));

Future<void> _open(WidgetTester tester, String title) async {
  await tester.tap(_row(title));
  await tester.pumpAndSettle();
}

Future<void> _pageMenu(WidgetTester tester) async {
  await tester.tap(find.bySemanticsLabel('Page menu'));
  await tester.pumpAndSettle();
}

Future<void> _rowMenu(WidgetTester tester, String title) async {
  await tester.tap(find.bySemanticsLabel('Options for $title'));
  await tester.pumpAndSettle();
}

Future<void> _choose(WidgetTester tester, String entry) async {
  // A long menu scrolls.
  await tester.ensureVisible(find.text(entry).last);
  await tester.pumpAndSettle();
  await tester.tap(find.text(entry).last);
  await tester.pumpAndSettle();
}

// The labels the open menu lists, top to bottom, its footer's notes left out.
List<String> _entries(WidgetTester tester) {
  final menu = find.bySemanticsLabel('Menu').last;
  final notes = tester
      .widgetList<Text>(find.descendant(of: find.byType(MenuNoteRows), matching: find.byType(Text)))
      .toSet();
  return [
    for (final text in tester.widgetList<Text>(
      find.descendant(of: menu, matching: find.byType(Text)),
    ))
      if (!notes.contains(text)) text.data!,
  ];
}

// The title field showing `title`, if it has the cursor with all of it selected.
bool _titleSelected(WidgetTester tester, String title) {
  final field = tester.widget<EditableText>(
    find.byWidgetPredicate((widget) => widget is EditableText && widget.controller.text == title),
  );
  final selection = field.controller.selection;
  return field.focusNode.hasFocus && selection.start == 0 && selection.end == title.length;
}

// The properties the last save wrote (the fake backend's frontmatter is their JSON).
Map<String, Object?> _savedProperties(FakeBackend backend) {
  final saved = backend.savedFrontmatter.last;
  return (jsonDecode(saved.substring(4, saved.length - 5)) as Map).cast<String, Object?>();
}

// Keeps what Clipboard.setData writes in `copied`.
void _watchClipboard(WidgetTester tester, void Function(String? text) copied) {
  final messenger = tester.binding.defaultBinaryMessenger;
  messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
    if (call.method == 'Clipboard.setData') copied((call.arguments as Map)['text'] as String?);
    return null;
  });
  addTearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));
}

void main() {
  group('entries', () {
    testWidgets('a Local page lists every entry in the React app\'s groups', (tester) async {
      await pumpShell(tester);
      await _open(tester, 'Journal');
      await _pageMenu(tester);
      // The open page also lists its outline after the open entries, the properties it can add
      // (page_menu_properties_test), and the agent entries after the strips.
      final added = ['Add property…'];
      const agent = [
        'Agent',
        'Agent access',
        'Let your agent read or edit this page',
        'Read only',
        'Request agent review…',
      ];
      final at = _everything.indexOf('Layout');
      final more = _everything.indexOf('More…');
      expect(_entries(tester), [
        'Open in new tab',
        'Outline…',
        ..._everything.skip(1).take(at - 1),
        ...added,
        ..._everything.skip(at).take(more - at),
        ...agent,
        'More…',
      ]);
      expect(find.text('Make into a space…'), findsNothing);
    });

    testWidgets('a row\'s ⋯ opens the same menu for its page', (tester) async {
      await pumpShell(tester);
      await _rowMenu(tester, 'Reading list');
      expect(_entries(tester), _everything);
    });

    testWidgets('a read-only vault’s page has no Share…, as it can’t move', (tester) async {
      await pumpShell(tester, backend: FakeBackend()..readOnly = true);
      await _open(tester, 'Journal');
      await _pageMenu(tester);
      expect(find.text('Layout'), findsOneWidget);
      expect(find.text('Share…'), findsNothing);
    });

    testWidgets('a Server page adds Make into a space…', (tester) async {
      await pumpShell(tester, backend: FakeBackend(paired: true));
      await _rowMenu(tester, 'Roadmap');
      final entries = _entries(tester);
      expect(entries, containsAll(['Share…', 'Make into a space…']));
      expect(entries.indexOf('Share…'), lessThan(entries.indexOf('More…')));
    });

    testWidgets('a guest\'s Server page has no Make into a space…', (tester) async {
      await pumpShell(tester, backend: FakeBackend(paired: true)..guest = true);
      await _rowMenu(tester, 'Roadmap');
      expect(find.text('Share…'), findsOneWidget);
      expect(find.text('Make into a space…'), findsNothing);
    });

    testWidgets('a viewer\'s space page offers only what leaves it as it is', (tester) async {
      final backend = FakeBackend(paired: true)
        ..spaceList.add(
          const SpaceInfo(
            slug: 'team',
            name: 'Team',
            role: 'viewer',
            agents: 'read_write',
            archived: false,
            members: 2,
            repos: [],
          ),
        )
        ..pages['space:team'] = {'space:team:Plans.md': 'Plans'};
      await pumpShell(tester, backend: backend);
      await _rowMenu(tester, 'Plans');
      final entries = _entries(tester);
      expect(entries, containsAll(['Open in new tab', 'More…']));
      for (final write in _writes) {
        expect(entries, isNot(contains(write)), reason: write);
      }
    });

    testWidgets('a page shared with the user can\'t be moved, renamed or binned', (tester) async {
      final backend = FakeBackend(paired: true)
        ..sharedRoots['shared:plan'] = true
        ..pages['shared:plan'] = {
          'shared:plan:Plan.md': 'Plan',
          'shared:plan:Plan/Notes.md': 'Notes',
        };
      await pumpShell(tester, backend: backend);
      await _rowMenu(tester, 'Plan');
      var entries = _entries(tester);
      expect(entries, containsAll(['Add sub-page', 'Layout']));
      for (final kept in ['Duplicate', 'Rename', 'Move to…', 'Move to Bin']) {
        expect(entries, isNot(contains(kept)), reason: kept);
      }
      await tester.tapAt(const Offset(1400, 880));
      await tester.pumpAndSettle();

      // A page inside it can.
      await tester.tap(find.bySemanticsLabel('Unfold Plan'));
      await tester.pumpAndSettle();
      await _rowMenu(tester, 'Notes');
      entries = _entries(tester);
      expect(entries, containsAll(['Rename', 'Move to Bin']));
    });

    testWidgets('a phone leaves out Open in new tab', (tester) async {
      await pumpShell(tester, size: const Size(390, 844));
      // A row has no ⋯ there; a long press opens its menu.
      expect(find.bySemanticsLabel('Options for Journal'), findsNothing);
      await tester.longPress(_row('Journal'));
      await tester.pumpAndSettle();
      final entries = _entries(tester);
      expect(entries, isNot(contains('Open in new tab')));
      expect(entries.take(2), ['Share…', 'Pin to sidebar']);
      expect(tester.takeException(), isNull);
    });
  });

  group('opening', () {
    testWidgets('a right-click on a row opens its menu', (tester) async {
      await pumpShell(tester);
      await tester.tap(
        _row('Journal'),
        buttons: kSecondaryMouseButton,
        kind: PointerDeviceKind.mouse,
      );
      await tester.pumpAndSettle();
      expect(_entries(tester), _everything);
    });

    testWidgets('a row stays lit while its menu is open', (tester) async {
      await pumpShell(tester);
      bool lit() {
        final hover = Palette.of(tester.element(_row('Journal'))).hover;
        return tester
            .widgetList<DecoratedBox>(
              find.ancestor(of: _row('Journal'), matching: find.byType(DecoratedBox)),
            )
            .any((box) => (box.decoration as BoxDecoration).color == hover);
      }

      expect(lit(), isFalse);
      await tester.tap(
        _row('Journal'),
        buttons: kSecondaryMouseButton,
        kind: PointerDeviceKind.mouse,
      );
      await tester.pumpAndSettle();
      expect(lit(), isTrue);
      await tester.tapAt(const Offset(1400, 880), kind: PointerDeviceKind.mouse);
      await tester.pumpAndSettle();
      expect(find.text('Move to Bin'), findsNothing);
      expect(lit(), isFalse);
    });

    testWidgets('Shift+F10 on a focused row opens its menu', (tester) async {
      await pumpShell(tester);
      Focus.of(tester.element(_row('Journal'))).requestFocus();
      await tester.pump();
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.f10);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await tester.pumpAndSettle();
      expect(_entries(tester), _everything);
    });

    testWidgets('a long press on a phone\'s row opens its menu without moving it', (tester) async {
      final backend = await pumpShell(tester, size: const Size(390, 844));
      await tester.longPress(_row('Journal'));
      await tester.pumpAndSettle();
      expect(_entries(tester), contains('Move to Bin'));
      expect(backend.pages['local']!.containsKey('Journal.md'), isTrue);
    });

    testDesktop('a row\'s ⋯ shows only while the pointer is over the row', (tester) async {
      await pumpShell(tester);
      Opacity actions() => tester.widget<Opacity>(
        find
            .ancestor(
              of: find.bySemanticsLabel('Options for Journal'),
              matching: find.byType(Opacity),
            )
            .first,
      );
      expect(actions().opacity, 0);
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      addTearDown(mouse.removePointer);
      await mouse.addPointer(location: Offset.zero);
      await mouse.moveTo(tester.getCenter(_row('Journal')));
      await tester.pump();
      expect(actions().opacity, 1);
    });

    testWidgets('opening a row\'s menu builds the menu and nothing else', (tester) async {
      await pumpShell(tester);
      await _open(tester, 'Journal');
      final mouse = await tester.createGesture(
        kind: PointerDeviceKind.mouse,
        buttons: kSecondaryMouseButton,
      );
      addTearDown(mouse.removePointer);
      await mouse.addPointer(location: Offset.zero);
      await mouse.moveTo(tester.getCenter(_row('Reading list')));
      await tester.pump();

      final counts = BuildCounts()..start();
      await mouse.down(tester.getCenter(_row('Reading list')));
      await mouse.up();
      await tester.pumpAndSettle();
      counts.stop();

      expect(find.text('Move to Bin'), findsOneWidget);
      expect(counts.of(RowBody), 0);
      expect(counts.of(TreeRowTile), 0);
      expect(counts.of(SideSection), 0);
      expect(counts.of(Sidebar), 0);
      expect(counts.of(TabFace), 0);
      expect(counts.of(MainArea), 0);
      expect(counts.of(PageBody), 0);
    });
  });

  group('Request agent review', () {
    const asked = 'Copied the review prompt for your agent.';

    Future<void> request(WidgetTester tester, String mode) async {
      await _pageMenu(tester);
      await _choose(tester, 'Request agent review…');
      await _choose(tester, mode);
      await tester.pump(const Duration(seconds: 1));
    }

    testWidgets('on a Local page with only Local showing, asks for comments only', (tester) async {
      String? copied;
      final backend = await pumpShell(tester);
      _watchClipboard(tester, (text) => copied = text);
      await _open(tester, 'Journal');
      await request(tester, 'Comments only');
      expect(
        copied,
        'Please review the CortexMD page “Journal” (Journal.md) with the kb_review_note tool, '
        'mode comment_only.\n'
        '1. Read it with kb_read for its text and rev_hash.\n'
        '2. Comment only: point out problems and ask questions, without rewriting anything. '
        'Leave out `suggestion`.\n'
        '3. Quote each passage exactly from one line of the text, with a few more words if it '
        'repeats.\n'
        '4. Send every annotation in one kb_review_note call with that rev_hash. Change the '
        'page no other way.',
      );
      expect(find.text(asked), findsOneWidget);
      expect(_savedProperties(backend)['review_mode'], 'comment_only');
    });

    testWidgets('on a Server page names it as it is, and asks for changes too', (tester) async {
      String? copied;
      final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
      _watchClipboard(tester, (text) => copied = text);
      await _open(tester, 'Roadmap');
      await request(tester, 'Comments and changes');
      expect(
        copied,
        'Please review the CortexMD page “Roadmap” (Roadmap.md) with the kb_review_note tool, '
        'mode suggest.\n'
        '1. Read it with kb_read for its text and rev_hash.\n'
        '2. Comment, and where a passage should change, give its replacement text as '
        '`suggestion` (one line).\n'
        '3. Quote each passage exactly from one line of the text, with a few more words if it '
        'repeats.\n'
        '4. Send every annotation in one kb_review_note call with that rev_hash. Change the '
        'page no other way.',
      );
      expect(_savedProperties(backend)['review_mode'], 'suggest');
    });

    testDesktop('on a Local page while the Server side shows, names it under @local/', (
      tester,
    ) async {
      String? copied;
      await pumpShell(tester, backend: FakeBackend(paired: true));
      _watchClipboard(tester, (text) => copied = text);
      await _open(tester, 'Journal');
      await request(tester, 'Comments only');
      expect(copied, contains('page “Journal” (@local/Journal.md) with'));
    });

    testWidgets('changes review_mode when it differs', (tester) async {
      final backend = FakeBackend()..properties['Journal.md'] = {'review_mode': 'comment_only'};
      await pumpShell(tester, backend: backend);
      await _open(tester, 'Journal');
      await request(tester, 'Comments and changes');
      expect(_savedProperties(backend)['review_mode'], 'suggest');
    });

    testWidgets('leaves the file alone when review_mode already matches', (tester) async {
      String? copied;
      final backend = FakeBackend()..properties['Journal.md'] = {'review_mode': 'suggest'};
      await pumpShell(tester, backend: backend);
      _watchClipboard(tester, (text) => copied = text);
      await _open(tester, 'Journal');
      await request(tester, 'Comments and changes');
      expect(copied, contains('mode suggest.'));
      expect(backend.savedFrontmatter, isEmpty);
    });

    testWidgets('copies nothing when app-core refuses the mode', (tester) async {
      String? copied;
      final backend = FakeBackend();
      await pumpShell(tester, backend: backend);
      _watchClipboard(tester, (text) => copied = text);
      await _open(tester, 'Journal');
      backend.propertyRefusal = 'review_mode must be one of the listed values.';
      await request(tester, 'Comments only');
      expect(copied, isNull);
      expect(
        find.text(
          'Couldn’t ask for a review of Journal. review_mode must be one of the listed values.',
        ),
        findsOneWidget,
      );
    });

    testWidgets('is not offered on a page that can\'t change', (tester) async {
      final backend = FakeBackend();
      await pumpShell(tester, backend: backend);
      shellWorkspace(tester).vaultReadOnly.value = true;
      await shellWorkspace(tester).refreshTrees();
      await _open(tester, 'Journal');
      await _pageMenu(tester);
      expect(_entries(tester), isNot(contains('Request agent review…')));
      expect(_entries(tester), contains('Agent access'));
    });

    testWidgets('is not offered for a page that isn\'t open', (tester) async {
      await pumpShell(tester);
      await _rowMenu(tester, 'Journal');
      expect(_entries(tester), isNot(contains('Request agent review…')));
    });
  });

  group('actions', () {
    testWidgets('Open in new tab opens the page in a tab after the current one', (tester) async {
      await pumpShell(tester);
      await _open(tester, 'Journal');
      await _rowMenu(tester, 'Reading list');
      await _choose(tester, 'Open in new tab');
      final tabs = shellWorkspace(tester).tabs;
      expect(tabs.tabs.value.length, 2);
      expect(tabs.currentPath.value, 'Reading list.md');
      expect((tabs.tabs.value.first.target.value as PageTarget).path, 'Journal.md');
    });

    testWidgets('Copy location copies the path inside its side\'s vault', (tester) async {
      String? copied;
      await pumpShell(tester, backend: FakeBackend(paired: true));
      _watchClipboard(tester, (text) => copied = text);
      await _rowMenu(tester, 'Roadmap');
      await _choose(tester, 'More…');
      await _choose(tester, 'Copy location');
      expect(copied, 'Roadmap.md');
      expect(find.text('Copied the file path.'), findsOneWidget);
    });

    testWidgets('Copy page contents copies the body as saved, typed edits included', (
      tester,
    ) async {
      String? copied;
      final backend = await pumpShell(tester);
      _watchClipboard(tester, (text) => copied = text);
      await _open(tester, 'Journal');
      await _pageMenu(tester);
      await _choose(tester, 'More…');
      await _choose(tester, 'Copy page contents');
      expect(copied, docJson(['Body of Journal.']));
      expect(find.text('Copied the page.'), findsOneWidget);
      expect(backend.saved, isEmpty);
    });

    testWidgets('Duplicate opens the copy with its title selected', (tester) async {
      final backend = await pumpShell(tester);
      await _rowMenu(tester, 'Journal');
      await _choose(tester, 'Duplicate');
      expect(backend.pages['local']!['Journal-copy.md'], 'Journal (copy)');
      expect(shellWorkspace(tester).tabs.currentPath.value, 'Journal-copy.md');
      expect(find.text('Duplicated Journal.'), findsOneWidget);
      expect(_titleSelected(tester, 'Journal (copy)'), isTrue);
    });

    testWidgets('Rename from a row opens the page with its title selected', (tester) async {
      await pumpShell(tester);
      await _rowMenu(tester, 'Reading list');
      await _choose(tester, 'Rename');
      expect(shellWorkspace(tester).tabs.currentPath.value, 'Reading list.md');
      expect(_titleSelected(tester, 'Reading list'), isTrue);
    });

    testWidgets('Add sub-page makes a page inside, unfolded and opened to be named', (
      tester,
    ) async {
      final backend = await pumpShell(tester);
      await _rowMenu(tester, 'Journal');
      await _choose(tester, 'Add sub-page');
      expect(backend.pages['local']!['Journal/Untitled 1.md'], 'Untitled');
      expect(shellWorkspace(tester).tabs.currentPath.value, 'Journal/Untitled 1.md');
      expect(_row('Untitled'), findsOneWidget);
    });

    testDesktop('a row\'s "+" adds a page inside it', (tester) async {
      final backend = await pumpShell(tester);
      await tester.tap(find.bySemanticsLabel('Add a page inside Reading list'));
      await tester.pumpAndSettle();
      expect(backend.pages['local']!['Reading list/Untitled 1.md'], 'Untitled');
    });

    testWidgets('Move to… finds a page by name and moves inside it', (tester) async {
      final backend = await pumpShell(tester);
      await _rowMenu(tester, 'Journal');
      await _choose(tester, 'Move to…');
      expect(find.byType(MovePicker), findsOneWidget);
      // Before typing: Top level is where it is, so the list starts with other pages, the
      // ones inside Projects naming it as their place.
      expect(find.text('Top level'), findsNothing);
      expect(
        find.descendant(of: find.byType(MovePicker), matching: find.text('Projects')),
        findsNWidgets(3),
      );
      // Not into itself.
      expect(
        find.descendant(of: find.byType(MovePicker), matching: find.text('Journal')),
        findsNothing,
      );

      await tester.enterText(
        find.descendant(of: find.byType(MovePicker), matching: find.byType(TextField)),
        'nat',
      );
      await tester.pumpAndSettle();
      expect(find.text('Projects / Native app'), findsNothing);
      expect(
        find.descendant(of: find.byType(MovePicker), matching: find.text('Native app')),
        findsOneWidget,
      );
      expect(
        find.descendant(of: find.byType(MovePicker), matching: find.text('Projects')),
        findsOneWidget,
      );
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      expect(find.byType(MovePicker), findsNothing);
      expect(backend.pages['local']!['Projects/Native app/Journal.md'], 'Journal');
      expect(find.text('Moved Journal inside Native app.'), findsOneWidget);
    });

    testWidgets('Move to… offers the top level to a page inside another', (tester) async {
      final backend = await pumpShell(tester);
      await tester.tap(find.bySemanticsLabel('Unfold Projects'));
      await tester.pumpAndSettle();
      await _rowMenu(tester, 'Native app');
      await _choose(tester, 'Move to…');
      await tester.tap(find.text('Top level'));
      await tester.pumpAndSettle();
      expect(backend.pages['local']!['Native app.md'], 'Native app');
    });

    testWidgets('History opens the page with its history beside it', (tester) async {
      await pumpShell(tester);
      await _open(tester, 'Journal');
      await tester.tap(find.bySemanticsLabel('History'));
      await tester.pumpAndSettle();
      expect(shellWorkspace(tester).tabs.currentPath.value, 'Journal.md');
      expect(shellWorkspace(tester).history.value, 'Journal.md');
      expect(find.byType(HistorySheet), findsOneWidget);
    });

    testWidgets('Move to Bin closes its tab, and Undo puts it back', (tester) async {
      final backend = await pumpShell(tester);
      await _open(tester, 'Projects');
      await _pageMenu(tester);
      await _choose(tester, 'Move to Bin');

      final workspace = shellWorkspace(tester);
      expect(backend.pages['local']!.containsKey('Projects.md'), isFalse);
      expect(backend.pages['local']!.containsKey('Projects/Native app.md'), isFalse);
      expect(workspace.tabs.currentPath.value, isNull);
      expect(_row('Projects'), findsNothing);
      expect(find.text('Moved Projects to the Bin.'), findsOneWidget);

      await tester.tap(find.text('Undo'));
      await tester.pumpAndSettle();
      expect(backend.pages['local']!['Projects/Native app.md'], 'Native app');
      expect(_row('Projects'), findsOneWidget);
      expect(find.text('Put Projects back.'), findsOneWidget);
    });

    testWidgets('the palette moves the open page too', (tester) async {
      await pumpShell(tester);
      await _open(tester, 'Journal');
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField).last, 'move');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Move page to…'));
      await tester.pumpAndSettle();
      expect(find.byType(MovePicker), findsOneWidget);
    });
  });
}
