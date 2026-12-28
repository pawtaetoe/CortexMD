// The notes' width and a page's font and text size (docs/03 §4; the React app's noteWidth.js
// and noteFont.js): the strips in the page menu, the defaults in Settings, where each is kept,
// and what a change rebuilds.
import 'package:cortexmd/src/core/device_store.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/state/page_fonts.dart';
import 'package:cortexmd/src/ui/layout.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Finder _row(String title) => find.descendant(of: find.byType(Sidebar), matching: find.text(title));

Future<void> _open(WidgetTester tester, String title) async {
  await tester.tap(_row(title));
  await tester.pumpAndSettle();
}

Future<void> _pageMenu(WidgetTester tester) async {
  await tester.tap(find.bySemanticsLabel('Page menu'));
  await tester.pumpAndSettle();
}

// Picks a choice on one of the open menu's strips by what screen readers say for it.
Future<void> _pick(WidgetTester tester, String spoken) async {
  // The menu may scroll.
  await tester.ensureVisible(find.bySemanticsLabel(spoken).last);
  await tester.pumpAndSettle();
  await tester.tap(find.bySemanticsLabel(spoken).last);
  await tester.pumpAndSettle();
}

Future<void> _closeMenu(WidgetTester tester) async {
  // Left of the page menu, which reaches the window's foot and is wide in the test font.
  await tester.tapAt(const Offset(400, 880));
  await tester.pumpAndSettle();
}

// The open page's text size, in pixels for the medium 16.
double _shownSize(WidgetTester tester) =>
    MediaQuery.textScalerOf(tester.element(find.byType(PageBody))).scale(16);

double _shownWidth(WidgetTester tester) => NoteWidth.of(tester.element(find.byType(PageBody)));

// The page's first body line as laid out.
Size _bodyLine(WidgetTester tester, String text) => tester.getSize(
  find.byWidgetPredicate((widget) => widget is EditableText && widget.controller.text == text),
);

void main() {
  group('kept per page', () {
    late MemoryDeviceStore store;
    late Appearance appearance;
    late PageFonts fonts;

    setUp(() {
      store = MemoryDeviceStore();
      appearance = Appearance(store);
      fonts = PageFonts(store, appearance)..load('/vault');
    });

    test('a page follows Settings until it chooses its own', () {
      expect((fonts.fontOf('a.md'), fonts.sizeOf('a.md')), (NoteFont.sans, TextSize.medium));
      fonts.chooseSize('a.md', TextSize.large);
      appearance.setSize(TextSize.small);
      expect(fonts.sizeOf('a.md'), TextSize.large);
      expect(fonts.sizeOf('b.md'), TextSize.small);
      expect(store.read('page-fonts:/vault'), {
        'a.md': {'size': 'large'},
      });
    });

    test('choosing the default again drops the choice', () {
      fonts
        ..chooseFont('a.md', NoteFont.serif)
        ..chooseSize('a.md', TextSize.large)
        ..chooseSize('a.md', TextSize.medium);
      expect(store.read('page-fonts:/vault'), {
        'a.md': {'font': 'serif'},
      });
      fonts.chooseFont('a.md', NoteFont.sans);
      expect(store.read('page-fonts:/vault'), isEmpty);
    });

    test('a choice follows its page when it moves and goes with it to the Bin', () {
      fonts.chooseSize('a.md', TextSize.small);
      fonts.chooseSize('a/b.md', TextSize.large);
      fonts.followMoves(const [MovedPage(from: 'a.md', to: 'c.md')]);
      expect(fonts.sizeOf('a.md'), TextSize.medium);
      expect(fonts.sizeOf('c.md'), TextSize.small);
      fonts.forget('a.md');
      expect(fonts.sizeOf('a/b.md'), TextSize.medium);
      expect(fonts.sizeOf('c.md'), TextSize.small);
    });

    test('each vault keeps its own, and unreadable ones are skipped', () {
      store.write('page-fonts:/other', {
        'x.md': {'size': 'huge', 'font': 'mono'},
        'y.md': 'large',
      });
      fonts.chooseSize('a.md', TextSize.large);
      fonts.load('/other');
      expect(fonts.sizeOf('a.md'), TextSize.medium);
      expect((fonts.fontOf('x.md'), fonts.sizeOf('x.md')), (NoteFont.mono, TextSize.medium));
      expect(fonts.sizeOf('y.md'), TextSize.medium);
    });

    test('the width is one setting, medium until chosen', () {
      expect(appearance.width.value, PageWidth.medium);
      appearance.setWidth(PageWidth.large);
      expect(Appearance(store).width.value, PageWidth.large);
    });
  });

  group('the page menu', () {
    testWidgets('lists the width, font and text size, the current ones checked', (tester) async {
      await pumpShell(tester);
      await _open(tester, 'Journal');
      await _pageMenu(tester);
      for (final label in ['Page width', 'Font', 'Text size']) {
        expect(find.text(label), findsOneWidget);
      }
      expect(
        tester.getSemantics(find.bySemanticsLabel('Medium width').last),
        isSemantics(isChecked: true),
      );
      expect(
        tester.getSemantics(find.bySemanticsLabel('Large width').last),
        isSemantics(isChecked: false),
      );
    });

    testWidgets('a text size is for that page only, and shows at once', (tester) async {
      final backend = await pumpShell(tester);
      await _open(tester, 'Journal');
      final medium = _bodyLine(tester, 'Body of Journal.').height;
      await _pageMenu(tester);
      await _pick(tester, 'Large text');

      // The menu stays open, the new size already behind it.
      expect(find.text('Text size'), findsOneWidget);
      expect(_shownSize(tester), 18);
      await _closeMenu(tester);
      expect(_bodyLine(tester, 'Body of Journal.').height, greaterThan(medium));
      expect(backend.device.read('page-fonts:/vault'), {
        'Journal.md': {'size': 'large'},
      });

      await _open(tester, 'Reading list');
      expect(_shownSize(tester), 16);
      expect(backend.saved, isEmpty, reason: 'the file never changes for it');
    });

    testWidgets('a font is for that page only', (tester) async {
      final backend = await pumpShell(tester);
      await _open(tester, 'Journal');
      await _pageMenu(tester);
      await _pick(tester, 'Serif font');
      await _closeMenu(tester);
      expect(DefaultTextStyle.of(tester.element(find.byType(PageBody))).style.fontFamily, 'serif');
      expect(backend.device.read('page-fonts:/vault'), {
        'Journal.md': {'font': 'serif'},
      });
    });

    testWidgets('the width is every page\'s, kept on the device', (tester) async {
      final backend = await pumpShell(tester);
      await _open(tester, 'Journal');
      expect(_shownWidth(tester), 864);
      await _pageMenu(tester);
      await _pick(tester, 'Large width');
      await _closeMenu(tester);
      expect(_shownWidth(tester), 1056);
      expect(backend.device.read('note-width'), 'large');

      await _open(tester, 'Reading list');
      expect(_shownWidth(tester), 1056);
      await _pageMenu(tester);
      await _pick(tester, 'Small width');
      await _closeMenu(tester);
      expect(_shownWidth(tester), 720);
    });

    testWidgets('a read-only page still offers them, as they change no file', (tester) async {
      final backend = FakeBackend(paired: true)
        ..sharedRoots['shared:plan'] = false
        ..pages['shared:plan'] = {'shared:plan:Plan.md': 'Plan'};
      await pumpShell(tester, backend: backend);
      await tester.tap(find.bySemanticsLabel('Options for Plan'));
      await tester.pumpAndSettle();
      expect(find.text('Text size'), findsOneWidget);
    });
  });

  group('Settings', () {
    testWidgets('sets the width and the text size of pages without their own', (tester) async {
      final backend = await pumpShell(tester);
      final workspace = shellWorkspace(tester);
      workspace.pageFonts.chooseSize('Reading list.md', TextSize.small);
      workspace.openSettings();
      await tester.pumpAndSettle();

      expect(find.text('Page width'), findsOneWidget);
      expect(find.text('Text size'), findsOneWidget);
      await tester.tap(find.bySemanticsLabel('Large text').last);
      await tester.tap(find.bySemanticsLabel('Small width').last);
      await tester.pumpAndSettle();
      expect(
        (backend.device.read('note-size'), backend.device.read('note-width')),
        ('large', 'small'),
      );

      await _open(tester, 'Journal');
      expect((_shownSize(tester), _shownWidth(tester)), (18, 720));
      await _open(tester, 'Reading list');
      expect(_shownSize(tester), 15);
    });
  });

  group('render scope', () {
    testWidgets('changing the width rebuilds no line, page, tab or row', (tester) async {
      await pumpShell(tester);
      await _open(tester, 'Journal');
      final workspace = shellWorkspace(tester);

      final counts = BuildCounts()..start();
      workspace.appearance.setWidth(PageWidth.large);
      await tester.pumpAndSettle();
      counts.stop();

      expect(_shownWidth(tester), 1056);
      expect(counts.of(PageLook), 0);
      expect(counts.of(PageBody), 0);
      expect(counts.of(LineRow), 0);
      expect(counts.of(MainArea), 0);
      expect(counts.of(TabFace), 0);
      expect(counts.of(Sidebar), 0);
      expect(counts.of(RowBody), 0);
    });

    testWidgets('changing a page\'s text size rebuilds no page, tab or row', (tester) async {
      await pumpShell(tester);
      await _open(tester, 'Journal');
      final workspace = shellWorkspace(tester);

      final counts = BuildCounts()..start();
      workspace.pageFonts.chooseSize('Journal.md', TextSize.large);
      await tester.pumpAndSettle();
      counts.stop();

      expect(_shownSize(tester), 18);
      expect(counts.of(PageBody), 0);
      expect(counts.of(MainArea), 0);
      expect(counts.of(TabFace), 0);
      expect(counts.of(Sidebar), 0);
      expect(counts.of(RowBody), 0);
    });

    testWidgets('another page\'s choice rebuilds nothing of the open one', (tester) async {
      await pumpShell(tester);
      await _open(tester, 'Journal');
      final workspace = shellWorkspace(tester);

      final counts = BuildCounts()..start();
      workspace.pageFonts.chooseSize('Reading list.md', TextSize.large);
      await tester.pumpAndSettle();
      counts.stop();

      expect(_shownSize(tester), 16);
      expect(counts.of(PageLook), 0);
      expect(counts.of(EditableText), 0);
    });
  });
}
