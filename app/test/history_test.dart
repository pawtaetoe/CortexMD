// A page's History: a version opens into the lines it and the page differ in, with Restore under
// them, so nobody restores without seeing what comes back.
import 'dart:async';

import 'package:cortexmd/src/editor/note_saver.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/ui/diff_hunk.dart';
import 'package:cortexmd/src/ui/history/history_sheet.dart';
import 'package:cortexmd/src/ui/kit/skeleton.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/editor_harness.dart';
import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/shown_text.dart';
import 'support/sweep.dart';
import 'support/tiptap.dart';

const _same = 'The same as the page now.';
const _notCompared = 'Your latest edits couldn’t be saved, so they aren’t in these lines.';

final _inSheet = find.byType(HistorySheet);
final _restore = find.descendant(of: _inSheet, matching: find.text('Restore'));

Finder _said(String words) =>
    find.descendant(of: _inSheet, matching: find.textContaining(words, findRichText: true));

PageVersion _version(String hash, {int hoursAgo = 0, String actor = 'you on Laptop'}) =>
    PageVersion(hash: hash, replacedAt: 1765180800 - hoursAgo * 3600, actor: actor);

List<DiffLine> _added(int lines) => [
  for (var at = 0; at < lines; at++) DiffLine(kind: 'added', text: 'Line $at'),
];

int _drawnLines(WidgetTester tester) => tester
    .widgetList<DiffHunk>(find.byType(DiffHunk))
    .fold(0, (sum, hunk) => sum + hunk.lines.length);

void main() {
  setUpAll(loadInter);

  // Journal with `versions`, one by default, and its History open.
  Future<FakeBackend> openHistory(
    WidgetTester tester, {
    FakeBackend? backend,
    List<PageVersion>? versions,
  }) async {
    final fake = backend ?? FakeBackend();
    fake.versions[editorPage] = versions ?? [_version('abc')];
    await openPage(tester, doc([p('Text.')]), backend: fake);
    shellWorkspace(tester).history.value = editorPage;
    await tester.pumpAndSettle();
    return fake;
  }

  Future<void> toggle(WidgetTester tester, {int at = 0}) async {
    await tester.tap(_said('Replaced by').at(at));
    await tester.pumpAndSettle();
  }

  testWidgets('a version opens into its lines, with Restore under them', (tester) async {
    final semantics = tester.ensureSemantics();
    final backend = await openHistory(tester);
    // Nothing is read, and nothing can be restored, before a version is open.
    expect(backend.comparedVersions, isEmpty);
    expect(_restore, findsNothing);
    final row = find.bySemanticsLabel(RegExp('replaced by you on Laptop'));
    expect(tester.getSemantics(row), isSemantics(hasExpandedState: true, isExpanded: false));

    await toggle(tester);
    expect(backend.comparedVersions, [(editorPage, 'abc')]);
    expect(tester.getSemantics(row), isSemantics(hasExpandedState: true, isExpanded: true));
    expect(
      _said(
        'Lines marked − (red) are on the page now. '
        'Lines marked + (green) are in this version.',
      ),
      findsOneWidget,
    );
    expect(
      find.bySemanticsLabel(
        'Plans for the week\n'
        'On the page now: Ship the calendar\n'
        'This version: Ship the calendar and the share dialog',
      ),
      findsOneWidget,
    );
    expect(
      tester.getTopLeft(_restore).dy,
      greaterThan(tester.getBottomLeft(find.byType(DiffHunk)).dy),
    );
    expect(backend.restoredVersions, isEmpty);

    await toggle(tester);
    expect(find.byType(DiffHunk), findsNothing);
    expect(_restore, findsNothing);
    semantics.dispose();
  });

  testWidgets('a version equal to the page says so and has nothing to restore', (tester) async {
    final backend = FakeBackend()..versionLines['abc'] = const [];
    await openHistory(tester, backend: backend);
    await toggle(tester);
    expect(_said(_same), findsOneWidget);
    expect(_said('Lines marked'), findsNothing);
    expect(_restore, findsNothing);
  });

  testWidgets('a slow compare shows bars, and a failed one why, with Try again', (tester) async {
    final gate = Completer<void>();
    final backend = FakeBackend()
      ..versionGate = gate
      ..versionFailures.add(const BridgeError(code: 'IO', message: 'The disk didn’t answer.'));
    await openHistory(tester, backend: backend);
    await toggle(tester);
    expect(find.descendant(of: _inSheet, matching: find.byType(Skeleton)), findsOneWidget);
    expect(_restore, findsNothing);

    gate.complete();
    await tester.pumpAndSettle();
    expect(_said('Couldn’t compare this version with the page.'), findsOneWidget);
    expect(_said('The disk didn’t answer.'), findsOneWidget);
    expect(_restore, findsNothing);

    // One that fails at once.
    backend
      ..versionGate = null
      ..versionFailures.add(const BridgeError(code: 'IO', message: 'Still no answer.'));
    await tester.tap(_said('Try again'));
    await tester.pumpAndSettle();
    expect(_said('Still no answer.'), findsOneWidget);

    // Trying again shows that it is being read, not the old reason.
    final again = backend.versionGate = Completer<void>();
    await tester.tap(_said('Try again'));
    await tester.pump();
    expect(_said('Couldn’t compare'), findsNothing);
    expect(find.descendant(of: _inSheet, matching: find.byType(Skeleton)), findsOneWidget);
    again.complete();
    await tester.pumpAndSettle();
    expect(find.byType(DiffHunk), findsOneWidget);
    expect(_restore, findsOneWidget);
  });

  testWidgets('a long page shows 200 lines at a time, with Restore in reach', (tester) async {
    final backend = FakeBackend()..versionLines['abc'] = [_added(150), _added(100), _added(1200)];
    await openHistory(tester, backend: backend);
    await toggle(tester);
    expect(_drawnLines(tester), 200);
    await tester.ensureVisible(_said('Show more lines (1,250 left)'));
    await tester.pumpAndSettle();
    expect(_restore.hitTestable(), findsOneWidget);

    await tester.tap(_said('Show more lines'));
    await tester.pumpAndSettle();
    expect(_drawnLines(tester), 400);
    expect(_said('Show more lines (1,050 left)'), findsOneWidget);
  });

  for (final (lines, more) in [(200, false), (201, true)]) {
    testWidgets('$lines changed lines ${more ? 'leave some to ask for' : 'all show'}', (
      tester,
    ) async {
      final backend = FakeBackend()..versionLines['abc'] = [_added(lines)];
      await openHistory(tester, backend: backend);
      await toggle(tester);
      expect(_drawnLines(tester), 200);
      expect(_said('Show more lines (1 left)'), more ? findsOneWidget : findsNothing);
    });
  }

  testWidgets('an open version is compared again once typing is saved', (tester) async {
    final backend = await openHistory(tester);
    await toggle(tester);
    shellWorkspace(tester).pages.setProperty(editorPage, 'status', 'done');
    await tester.pump();
    // Looking at a version saves nothing itself.
    expect(backend.saved, isEmpty);
    expect(backend.comparedVersions, hasLength(1));

    backend.versionLines['abc'] = const [
      [DiffLine(kind: 'removed', text: 'status: done')],
    ];
    await tester.pump(saveDelay);
    await tester.pumpAndSettle();
    expect(backend.saved, hasLength(1));
    expect(backend.comparedVersions, hasLength(2));
    expect(_said('status: done'), findsOneWidget);
    expect(_said(_notCompared), findsNothing);
  });

  testWidgets('says when edits that couldn’t be saved are left out', (tester) async {
    final backend = FakeBackend()
      ..saveFails = const BridgeError(code: 'IO', message: 'The disk is full.');
    await openHistory(tester, backend: backend);
    shellWorkspace(tester).pages.setProperty(editorPage, 'status', 'done');
    await tester.pump(saveDelay);
    await tester.pumpAndSettle();
    await toggle(tester);
    expect(_said(_notCompared), findsOneWidget);

    backend.saveFails = null;
    await shellWorkspace(tester).pages.saveAll();
    await tester.pumpAndSettle();
    expect(_said(_notCompared), findsNothing);
  });

  testDesktop('restoring keeps the version open, now the same as the page', (tester) async {
    final backend = await openHistory(tester);
    await toggle(tester);
    // The page as it was goes on top.
    backend
      ..versions[editorPage] = [_version('new', actor: 'you, restoring'), _version('abc')]
      ..revs[editorPage] = 'rev-restored'
      ..versionLines['abc'] = const [];
    Focus.of(tester.element(_restore)).requestFocus();
    await tester.pump();
    await press(tester, LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(backend.restoredVersions, [(editorPage, 'abc')]);
    expect(_said('Replaced by'), findsNWidgets(2));
    expect(_said(_same), findsOneWidget);
    expect(
      tester.getTopLeft(_said(_same)).dy,
      greaterThan(tester.getTopLeft(_said('Replaced by you on Laptop')).dy),
    );

    // The focus is on the row, whose Enter closes it.
    await press(tester, LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(_said(_same), findsNothing);
  });

  testWidgets('an open version stays open while scrolled out of sight', (tester) async {
    final backend = await openHistory(
      tester,
      versions: [for (var at = 0; at < 60; at++) _version('v$at', hoursAgo: at)],
    );
    await toggle(tester);
    final list = find.descendant(of: _inSheet, matching: find.byType(ListView));
    await tester.drag(list, const Offset(0, -2500));
    await tester.pumpAndSettle();
    expect(_restore.hitTestable(), findsNothing);
    await tester.drag(list, const Offset(0, 2500));
    await tester.pumpAndSettle();
    expect(_restore.hitTestable(), findsOneWidget);
    expect(backend.comparedVersions, hasLength(1));
  });

  // Not lower than a small phone held upright: there the sheet's heading takes the list's room.
  for (final (height, scale) in [(640.0, 1.0), (640.0, 2.0), (900.0, 1.0), (900.0, 2.0)]) {
    testWidgets('an open version fits every width $height high at text size $scale', (
      tester,
    ) async {
      final backend = FakeBackend()
        ..versionLines['abc'] = [
          [DiffLine(kind: 'removed', text: 'unbroken' * 20), ..._added(250)],
        ];
      await openHistory(tester, backend: backend);
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      for (final width in sweepWidths) {
        tester.view.physicalSize = Size(width, height);
        await tester.pumpAndSettle();
        // Another shell takes over at a phone's width, with History closed.
        if (_inSheet.evaluate().isEmpty) {
          final history = shellWorkspace(tester).history..value = null;
          await tester.pumpAndSettle();
          history.value = editorPage;
          await tester.pumpAndSettle();
        }
        if (_restore.evaluate().isEmpty) await toggle(tester);
        expect(tester.takeException(), isNull, reason: 'at $width');
        for (final button in [_said('Show more lines (51 left)'), _restore]) {
          await tester.ensureVisible(button);
          await tester.pumpAndSettle();
          expect(button.hitTestable(), findsOneWidget, reason: 'at $width');
        }
      }
    });
  }
}
