// The sidebar's parity with the React app: Calendar and Settings marked current, Collapse
// all, a page dropped back to the top level, a folded page unfolding under a resting drag,
// and a side's heading buttons at its right edge.
import 'package:cortexmd/src/state/page_actions.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/sidebar/section_heading.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/views/bin_view.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Finder _row(String title) => find.descendant(of: find.byType(RowBody), matching: find.text(title));

bool _current(WidgetTester tester, String label) => tester
    .widget<Pressable>(
      find.descendant(of: find.widgetWithText(FootButton, label), matching: find.byType(Pressable)),
    )
    .selected;

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('Calendar and Settings show as current while their tab is open', (tester) async {
    await pumpShell(tester);
    expect(_current(tester, 'Calendar'), isFalse);

    await _tap(tester, find.text('Calendar'));
    expect(_current(tester, 'Calendar'), isTrue);
    expect(_current(tester, 'Settings'), isFalse);

    final counts = BuildCounts()..start();
    await _tap(tester, find.text('Settings'));
    expect(_current(tester, 'Calendar'), isFalse);
    expect(_current(tester, 'Settings'), isTrue);
    // Only the two buttons whose mark moved redraw, not the rows.
    expect(counts.of(FootButton), 0);
    expect(counts.of(TreeRowTile), 0);
    expect(counts.of(Sidebar), 0);
    counts.stop();

    await _tap(tester, _row('Journal'));
    expect(_current(tester, 'Settings'), isFalse);
  });

  testDesktop('rows take a line of the text at twice the size, with room around it', (
    tester,
  ) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await pumpShell(tester);

    // 14 px text at 2x is 28 px; a line of 1.1 and 8 px above and below make 46.8.
    final height = tester.getSize(find.byType(TreeRowTile).first).height;
    expect(height, closeTo(46.8, 0.01));
    // The title fits its row, whole.
    expect(tester.getSize(_row('Journal')).height, lessThanOrEqualTo(height));
    expect(tester.takeException(), isNull);
  });

  testWidgets('Collapse all folds every page and shows only while one is open', (tester) async {
    await pumpShell(tester);
    expect(find.bySemanticsLabel('Collapse all pages'), findsNothing);

    await _tap(tester, find.bySemanticsLabel('Unfold Projects'));
    expect(_row('Native app'), findsOneWidget);
    expect(find.bySemanticsLabel('Collapse all pages'), findsOneWidget);

    await _tap(tester, find.bySemanticsLabel('Collapse all pages'));
    expect(_row('Native app'), findsNothing);
    expect(find.bySemanticsLabel('Unfold Projects'), findsOneWidget);
    expect(find.bySemanticsLabel('Collapse all pages'), findsNothing);
  });

  testDesktop('a sub-page dropped on the Pages heading goes back to the top level', (tester) async {
    final backend = await pumpShell(tester);
    await _tap(tester, find.bySemanticsLabel('Unfold Projects'));
    await _drag(tester, _row('Native app'), find.text('Pages'));

    expect(backend.pages['local'], contains('Native app.md'));
    expect(backend.pages['local'], isNot(contains('Projects/Native app.md')));
  });

  testDesktop('a sub-page dropped below the pages goes back to the top level', (tester) async {
    final backend = await pumpShell(tester);
    await _tap(tester, find.bySemanticsLabel('Unfold Projects'));
    final below = tester.getBottomLeft(_row('Reading list')) + const Offset(40, 60);
    await _dragTo(tester, _row('Native app'), below);

    expect(backend.pages['local'], contains('Native app.md'));
  });

  testDesktop('a folded page unfolds once a drag rests on it for 600 ms', (tester) async {
    await pumpShell(tester);
    expect(_row('Native app'), findsNothing);
    final gesture = await tester.startGesture(tester.getCenter(_row('Journal')));
    await gesture.moveBy(const Offset(0, 4));
    await tester.pump();
    await gesture.moveTo(tester.getCenter(_row('Projects')));
    await tester.pump(const Duration(milliseconds: 300));
    expect(_row('Native app'), findsNothing);

    await tester.pump(const Duration(milliseconds: 350));
    await tester.pump();
    expect(_row('Native app'), findsOneWidget);

    await gesture.up();
    await tester.pumpAndSettle();
  });

  testWidgets('a drag that passes over a folded page leaves it folded', (tester) async {
    await pumpShell(tester);
    final gesture = await tester.startGesture(tester.getCenter(_row('Journal')));
    await gesture.moveBy(const Offset(0, 4));
    await tester.pump();
    await gesture.moveTo(tester.getCenter(_row('Projects')));
    await tester.pump(const Duration(milliseconds: 200));
    await gesture.moveTo(tester.getCenter(_row('Reading list')));
    await tester.pump(const Duration(milliseconds: 800));
    expect(_row('Native app'), findsNothing);

    await gesture.up();
    await tester.pumpAndSettle();
  });

  testWidgets('a side’s heading keeps its buttons at its right edge', (tester) async {
    await pumpShell(tester, backend: FakeBackend(paired: true));
    final heading = find.ancestor(
      of: find.text('This device'),
      matching: find.byType(SectionHeading),
    );
    final add = find.descendant(
      of: heading,
      matching: find.bySemanticsLabel('New page in This device'),
    );
    final menu = find.descendant(of: heading, matching: find.bySemanticsLabel('This device menu'));
    expect(add, findsOneWidget);
    expect(menu, findsOneWidget);
    // The last button, the section's ⋯ menu, sits at the edge with New page beside it.
    final edge = tester.getTopRight(heading).dx;
    expect(edge - tester.getTopRight(menu).dx, lessThan(12));
    expect(tester.getTopRight(add).dx, lessThanOrEqualTo(tester.getTopLeft(menu).dx));
  });

  testWidgets('one Bin in the foot serves every side, none on their headings', (tester) async {
    await pumpShell(tester, backend: FakeBackend(paired: true));
    expect(find.bySemanticsLabel(RegExp('^Bin in ')), findsNothing);
    await tester.tap(find.text('Bin'));
    await tester.pumpAndSettle();
    expect(find.text('Bin in Synced'), findsOneWidget);
  });

  testWidgets('the Bin opens on the side a page last went there from', (tester) async {
    final fake = await pumpShell(tester, backend: FakeBackend(paired: true));
    final workspace = shellWorkspace(tester);
    await workspace.binPage('Journal.md');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Bin'));
    await tester.pumpAndSettle();
    expect(find.text('Bin in This device'), findsOneWidget);
    expect(
      find.descendant(of: find.byType(BinView), matching: find.text('Journal')),
      findsOneWidget,
    );

    await workspace.binPage('server:Team notes.md');
    await tester.pumpAndSettle();
    await tester.tap(find.descendant(of: find.byType(Sidebar), matching: find.text('Bin')));
    await tester.pumpAndSettle();
    expect(find.text('Bin in Synced'), findsOneWidget);
    expect(
      find.descendant(of: find.byType(BinView), matching: find.text('Team notes')),
      findsOneWidget,
    );

    // Signed out since: that side has no Bin to show.
    fake.pages.remove('server');
    await workspace.refreshTrees();
    workspace.openBin();
    await tester.pumpAndSettle();
    expect(workspace.tabs.current.value, const BinTarget('local'));
  });

  testWidgets('a page that couldn’t be made says why after a space', (tester) async {
    final fake = await pumpShell(tester);
    fake.failNext = 'The disk is full.';
    await shellWorkspace(tester).newPage();
    await tester.pumpAndSettle();
    expect(find.text('Couldn’t make a page. The disk is full.'), findsOneWidget);
  });
}

Future<void> _drag(WidgetTester tester, Finder from, Finder to) =>
    _dragTo(tester, from, tester.getCenter(to));

Future<void> _dragTo(WidgetTester tester, Finder from, Offset to) async {
  final gesture = await tester.startGesture(tester.getCenter(from));
  await gesture.moveBy(const Offset(0, 4));
  await tester.pump();
  await gesture.moveTo(to);
  await tester.pump();
  await gesture.up();
  await tester.pumpAndSettle();
}
