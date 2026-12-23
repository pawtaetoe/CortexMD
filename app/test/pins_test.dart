// Pinned pages (docs/03 §4): Pin to sidebar and Unpin in the page menu, the Pinned section at
// the top of the sidebar in the user's order, kept as the React app keeps them, following
// moves and the Bin, and rebuilding nothing else.
import 'package:cortexmd/src/core/device_store.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/state/page_actions.dart';
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/state/pins.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/pinned_section.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

// The fake backend's vault folder keys what is kept per vault.
const _key = 'pins:/vault';

Finder _pinned(String title) =>
    find.descendant(of: find.byType(PinnedSection), matching: find.text(title));

// The pinned titles, top to bottom.
List<String> _pinnedTitles(WidgetTester tester) => [
  for (final body in tester.widgetList<PinnedBody>(find.byType(PinnedBody))) body.title,
];

Future<void> _rowMenu(WidgetTester tester, String title, {bool pinnedRow = false}) async {
  final buttons = find.bySemanticsLabel('Options for $title');
  await tester.tap(pinnedRow ? buttons.first : buttons.last);
  await tester.pumpAndSettle();
}

Future<void> _choose(WidgetTester tester, String entry) async {
  await tester.tap(find.text(entry).last);
  await tester.pumpAndSettle();
}

Future<FakeBackend> _withPins(WidgetTester tester, List<String> pins) async {
  final device = MemoryDeviceStore()..write(_key, pins);
  return pumpShell(tester, backend: FakeBackend(device: device));
}

void main() {
  group('Pins', () {
    test('keeps each vault’s pins apart, in the order pinned', () {
      final device = MemoryDeviceStore()..write('pins:/other', ['x.md']);
      final pins = Pins(device)..load('/vault');
      pins
        ..toggle('b.md')
        ..toggle('a.md');
      expect(device.read(_key), ['b.md', 'a.md']);
      expect(device.read('pins:/other'), ['x.md']);
      pins.toggle('b.md');
      expect(pins.paths.value, ['a.md']);
    });

    test('reads only strings from what was kept', () {
      final device = MemoryDeviceStore()..write(_key, ['a.md', 3, null, 'b.md']);
      expect((Pins(device)..load('/vault')).paths.value, ['a.md', 'b.md']);
      expect((Pins(MemoryDeviceStore()..write(_key, 'a.md'))..load('/vault')).paths.value, []);
    });

    test('moves a pin to a place, clamped to the ends', () {
      final pins = Pins(MemoryDeviceStore())..load('/vault');
      for (final path in ['a.md', 'b.md', 'c.md']) {
        pins.toggle(path);
      }
      pins.move('c.md', 0);
      expect(pins.paths.value, ['c.md', 'a.md', 'b.md']);
      pins.move('c.md', 9);
      expect(pins.paths.value, ['a.md', 'b.md', 'c.md']);
      pins.move('missing.md', 0);
      expect(pins.paths.value, ['a.md', 'b.md', 'c.md']);
    });

    test('follows moves and drops a binned page with its sub-pages', () {
      final pins = Pins(MemoryDeviceStore())..load('/vault');
      for (final path in ['Projects.md', 'Projects/Native app.md', 'Journal.md']) {
        pins.toggle(path);
      }
      pins.followMoves([const MovedPage(from: 'Journal.md', to: 'Archive/Journal.md')]);
      expect(pins.paths.value, ['Projects.md', 'Projects/Native app.md', 'Archive/Journal.md']);
      pins.forget('Projects.md');
      expect(pins.paths.value, ['Archive/Journal.md']);
    });

    test('a bin put back under another name pins it again in its old places', () {
      final pins = Pins(MemoryDeviceStore())..load('/vault');
      for (final path in ['Projects.md', 'Journal.md', 'Projects/Native app.md']) {
        pins.toggle(path);
      }
      final putBack = pins.forget('Projects.md');
      putBack('Projects 2.md');
      expect(pins.paths.value, ['Projects 2.md', 'Journal.md', 'Projects 2/Native app.md']);
    });
  });

  testWidgets('no pins, no Pinned section', (tester) async {
    await pumpShell(tester);
    expect(find.text('Pinned'), findsNothing);
  });

  testWidgets('Pin to sidebar from a row’s menu adds the page under Pinned', (tester) async {
    final fake = await pumpShell(tester);
    await _rowMenu(tester, 'Reading list');
    await _choose(tester, 'Pin to sidebar');

    expect(find.text('Pinned'), findsOneWidget);
    expect(_pinnedTitles(tester), ['Reading list']);
    expect(fake.device.read(_key), ['Reading list.md']);

    await _rowMenu(tester, 'Reading list', pinnedRow: true);
    expect(find.text('Unpin from sidebar'), findsOneWidget);
    await _choose(tester, 'Unpin from sidebar');
    expect(find.text('Pinned'), findsNothing);
    expect(fake.device.read(_key), <String>[]);
  });

  testWidgets('Pin to sidebar from the page’s menu', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.descendant(of: find.byType(Sidebar), matching: find.text('Journal')));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    await _choose(tester, 'Pin to sidebar');
    expect(_pinnedTitles(tester), ['Journal']);
  });

  testWidgets('pins kept for the vault show in their order; missing pages wait unshown', (
    tester,
  ) async {
    final fake = await _withPins(tester, ['Journal.md', 'Gone.md', 'Projects/Native app.md']);
    expect(_pinnedTitles(tester), ['Journal', 'Native app']);
    expect(fake.device.read(_key), ['Journal.md', 'Gone.md', 'Projects/Native app.md']);
  });

  testWidgets('a pinned row opens its page, its mark lit, and Ctrl+click opens behind', (
    tester,
  ) async {
    await _withPins(tester, ['Journal.md', 'Reading list.md']);
    await tester.tap(_pinned('Journal'));
    await tester.pumpAndSettle();
    final tabs = shellWorkspace(tester).tabs;
    expect(tabs.current.value, const PageTarget('Journal.md', 'Journal'));
    expect(tester.widget<PinnedBody>(find.byType(PinnedBody).first).open, isTrue);

    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.tap(_pinned('Reading list'));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(tabs.current.value, const PageTarget('Journal.md', 'Journal'));
    expect(tabs.tabs.value.last.target.value, const PageTarget('Reading list.md', 'Reading list'));
  });

  testWidgets('the section hides while searching', (tester) async {
    await _withPins(tester, ['Journal.md']);
    await tester.enterText(find.byType(TextField).first, 'Read');
    await tester.pumpAndSettle();
    expect(find.text('Pinned'), findsNothing);
    await tester.enterText(find.byType(TextField).first, '');
    await tester.pumpAndSettle();
    expect(find.text('Pinned'), findsOneWidget);
  });

  testWidgets('Alt+↓ and Alt+↑ move the focused pin, past unshown ones too', (tester) async {
    final fake = await _withPins(tester, ['Journal.md', 'Gone.md', 'Reading list.md']);
    Focus.of(tester.element(_pinned('Journal'))).requestFocus();
    await tester.pump();

    await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
    await tester.pumpAndSettle();
    expect(_pinnedTitles(tester), ['Reading list', 'Journal']);
    expect(fake.device.read(_key), ['Gone.md', 'Reading list.md', 'Journal.md']);

    await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
    await tester.pumpAndSettle();
    expect(_pinnedTitles(tester), ['Journal', 'Reading list']);
  });

  testWidgets('a pin drags to a new place', (tester) async {
    await _withPins(tester, ['Journal.md', 'Reading list.md', 'Projects.md']);
    final from = tester.getCenter(_pinned('Projects'));
    final to = tester.getTopLeft(_pinned('Journal')) + const Offset(4, 2);
    final gesture = await tester.startGesture(from, kind: PointerDeviceKind.mouse);
    await gesture.moveBy(const Offset(0, -10));
    await gesture.moveTo(to);
    await tester.pump();
    await gesture.up();
    await tester.pumpAndSettle();
    expect(_pinnedTitles(tester), ['Projects', 'Journal', 'Reading list']);
  });

  testWidgets('a pinned page moved to the Bin leaves Pinned', (tester) async {
    final fake = await _withPins(tester, ['Journal.md', 'Reading list.md']);
    await shellWorkspace(tester).binPage('Journal.md');
    await tester.pumpAndSettle();
    expect(_pinnedTitles(tester), ['Reading list']);
    expect(fake.device.read(_key), ['Reading list.md']);
  });

  testWidgets('undoing a bin keeps the page pinned', (tester) async {
    final fake = await _withPins(tester, ['Projects.md', 'Journal.md', 'Projects/Native app.md']);
    await shellWorkspace(tester).binPage('Projects.md');
    await tester.pumpAndSettle();
    expect(_pinnedTitles(tester), ['Journal']);

    await tester.tap(find.text('Undo'));
    await tester.pumpAndSettle();
    expect(_pinnedTitles(tester), ['Projects', 'Journal', 'Native app']);
    expect(fake.device.read(_key), ['Projects.md', 'Journal.md', 'Projects/Native app.md']);
  });

  testWidgets('undoing a bin keeps the page’s view and folds', (tester) async {
    await pumpShell(tester);
    final workspace = shellWorkspace(tester);
    workspace.views.set('Projects.md', PageMode.table);
    workspace.openViews.set('Projects.md', 'Open tasks');
    workspace.pageFonts.set('Projects/Native app.md', (font: NoteFont.mono, size: null));
    workspace.headingFolds.set('Projects/Native app.md', ['h-goals']);
    workspace.sidebar.toggle('Projects');
    await workspace.binPage('Projects.md');
    await tester.pumpAndSettle();
    expect(workspace.views.of('Projects.md').value, PageMode.document);
    expect(workspace.headingFolds.of('Projects/Native app.md').value, isEmpty);
    expect(workspace.sidebar.isExpanded('Projects'), isFalse);

    await tester.tap(find.text('Undo'));
    await tester.pumpAndSettle();
    expect(workspace.views.of('Projects.md').value, PageMode.table);
    expect(workspace.openViews.of('Projects.md').value, 'Open tasks');
    expect(workspace.pageFonts.of('Projects/Native app.md').value.font, NoteFont.mono);
    expect(workspace.headingFolds.of('Projects/Native app.md').value, ['h-goals']);
    expect(workspace.sidebar.isExpanded('Projects'), isTrue);
    expect(find.descendant(of: find.byType(Sidebar), matching: find.text('Native app')), findsOne);
  });

  testWidgets('a pinned page moved stays pinned at its new path', (tester) async {
    final fake = await _withPins(tester, ['Journal.md']);
    await shellWorkspace(tester).movePage('Journal.md', parent: 'Projects.md');
    await tester.pumpAndSettle();
    expect(_pinnedTitles(tester), ['Journal']);
    expect(fake.device.read(_key), ['Projects/Journal.md']);
  });

  group('render scope', () {
    testWidgets('pinning rebuilds the Pinned section only', (tester) async {
      await _withPins(tester, ['Journal.md']);
      await tester.tap(find.descendant(of: find.byType(Sidebar), matching: find.text('Projects')));
      await tester.pumpAndSettle();

      final counts = BuildCounts()..start();
      shellWorkspace(tester).pins.toggle('Reading list.md');
      await tester.pumpAndSettle();
      counts.stop();

      expect(counts.of(PinnedRow), 2);
      expect(counts.of(RowBody), 0);
      expect(counts.of(SideSection), 0);
      expect(counts.of(Sidebar), 0);
      expect(counts.of(MainArea), 0);
      expect(counts.of(PageBody), 0);
    });

    testWidgets('a page switch rebuilds the two pinned rows whose mark moved', (tester) async {
      await _withPins(tester, ['Journal.md', 'Reading list.md', 'Projects.md']);
      await tester.tap(_pinned('Journal'));
      await tester.pumpAndSettle();

      final counts = BuildCounts()..start();
      await tester.tap(_pinned('Reading list'));
      await tester.pumpAndSettle();
      counts.stop();

      expect(counts.of(PinnedBody), 2);
      expect(counts.of(PinnedRow), 0);
      expect(counts.of(PinnedSection), 0);
    });
  });
}
