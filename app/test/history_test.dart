// A page's History: a version opens into the lines it and the page differ in, with Restore under
// them, so nobody restores without seeing what comes back.
import 'dart:async';

import 'package:cortexmd/src/editor/note_saver.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/ui/diff_hunk.dart';
import 'package:cortexmd/src/ui/history/history_sheet.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/hands.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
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
final _close = find.descendant(of: _inSheet, matching: find.byIcon(AppIcons.close));
final _closeButton = find.ancestor(of: _close, matching: find.byType(Pressable));

Finder _said(String words) =>
    find.descendant(of: _inSheet, matching: find.textContaining(words, findRichText: true));

PageVersion _version(String hash, {int hoursAgo = 0, String actor = 'human'}) =>
    PageVersion(hash: hash, replacedAt: 1765180800 - hoursAgo * 3600, actor: actor);

List<DiffLine> _added(int lines) => [
  for (var at = 0; at < lines; at++) DiffLine(kind: 'added', text: 'Line $at'),
];

// Counts the saves each restore came after.
class _Restores extends FakeBackend {
  final after = <int>[];

  @override
  Future<void> restoreVersion(String path, String hash) {
    after.add(saved.length);
    return super.restoreVersion(path, hash);
  }
}

int _drawnLines(WidgetTester tester) => tester
    .widgetList<DiffHunk>(find.byType(DiffHunk))
    .fold(0, (sum, hunk) => sum + hunk.lines.length);

void main() {
  setUpAll(loadAppFonts);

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
    final row = find.bySemanticsLabel(RegExp('replaced by you'));
    expect(tester.getSemantics(row), isSemantics(hasExpandedState: true, isExpanded: false));

    await toggle(tester);
    expect(backend.comparedVersions, [(editorPage, 'abc')]);
    expect(tester.getSemantics(row), isSemantics(hasExpandedState: true, isExpanded: true));
    expect(
      _said(
        'Struck lines, marked −, are on the page now. '
        'Underlined lines, marked +, are in this version.',
      ),
      findsOneWidget,
    );
    // Told apart by shape, not red and green.
    for (final (words, decoration) in [
      ('Ship the calendar', TextDecoration.lineThrough),
      ('Ship the calendar and the share dialog', TextDecoration.underline),
    ]) {
      expect(tester.widget<Text>(find.text(words)).style!.decoration, decoration);
    }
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

  // A row's actor replaced the version; sync and outside writes are nobody's hand.
  for (final (actor, words, mark) in [
    ('human', 'Replaced by you', PersonMark),
    ('agent', 'Replaced by your agent', AgentMark),
    ('sync', 'Replaced by a synced device', null),
    ('outside', 'Replaced by another app', null),
    ('unheard-of', 'Replaced', null),
  ]) {
    testWidgets('a row replaced by “$actor” reads “$words”', (tester) async {
      final semantics = tester.ensureSemantics();
      await openHistory(tester, versions: [_version('abc', actor: actor)]);
      expect(find.descendant(of: _inSheet, matching: find.text(words)), findsOneWidget);
      expect(find.bySemanticsLabel(RegExp(', ${words.toLowerCase()}\$')), findsOneWidget);
      for (final type in [PersonMark, AgentMark]) {
        expect(
          find.descendant(of: _inSheet, matching: find.byType(type)),
          type == mark ? findsOneWidget : findsNothing,
        );
      }
      semantics.dispose();
    });
  }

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

  testWidgets('what was typed is saved before a version is restored', (tester) async {
    final backend = _Restores();
    await openHistory(tester, backend: backend);
    await toggle(tester);
    shellWorkspace(tester).pages.setProperty(editorPage, 'status', 'done');
    await tester.ensureVisible(_restore);
    await tester.tap(_restore);
    await tester.pumpAndSettle();
    expect(backend.after, [1]);
    // Nothing is left to save over the restored version.
    await tester.pump(saveDelay);
    await tester.pumpAndSettle();
    expect(backend.saveTries, hasLength(1));
  });

  testWidgets('nothing is restored when what was typed can’t be saved', (tester) async {
    final backend = await openHistory(tester);
    await toggle(tester);
    backend.saveFails = const BridgeError(code: 'IO', message: 'The disk is full.');
    shellWorkspace(tester).pages.setProperty(editorPage, 'status', 'done');
    await tester.ensureVisible(_restore);
    await tester.tap(_restore);
    await tester.pumpAndSettle();
    expect(backend.restoredVersions, isEmpty);
    expect(find.textContaining('Couldn’t save what you typed in Journal'), findsOneWidget);
    expect(shellWorkspace(tester).pages.propertiesOf(editorPage), containsPair('status', 'done'));
    backend.saveFails = null;
    expect(await shellWorkspace(tester).pages.saveAll(), isTrue);
  });

  testDesktop('restoring keeps the version open, now the same as the page', (tester) async {
    final backend = await openHistory(tester);
    await toggle(tester);
    // The page as it was goes on top.
    backend
      ..versions[editorPage] = [_version('new', actor: 'sync'), _version('abc')]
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
      greaterThan(tester.getTopLeft(_said('Replaced by you')).dy),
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

  for (final (height, scale) in [
    (360.0, 1.0),
    (360.0, 2.0),
    (640.0, 1.0),
    (640.0, 2.0),
    (900.0, 1.0),
    (900.0, 2.0),
  ]) {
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
        // In the lowest windows the note is all that shows until it is swiped away.
        if (_said('Replaced by').evaluate().isEmpty) {
          await tester.drag(_said('Earlier versions of'), Offset(0, -height / 2));
          await tester.pumpAndSettle();
        }
        if (_restore.evaluate().isEmpty) await toggle(tester);
        expect(tester.takeException(), isNull, reason: 'at $width');
        for (final button in [_said('Show more lines (51 left)'), _restore]) {
          await tester.ensureVisible(button);
          await tester.pumpAndSettle();
          expect(button.hitTestable(), findsOneWidget, reason: 'at $width');
          expect(_close.hitTestable(), findsOneWidget, reason: 'at $width');
        }
      }
    });
  }

  group('in a low window', () {
    final list = find.descendant(of: _inSheet, matching: find.byType(ListView));
    final note = _said('Earlier versions of');

    Future<void> openLow(
      WidgetTester tester, {
      required double scale,
      double width = 740,
      FakeBackend? backend,
      int versions = 30,
    }) async {
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await openHistory(
        tester,
        backend: backend,
        versions: [for (var at = 0; at < versions; at++) _version('v$at', hoursAgo: at)],
      );
      shellWorkspace(tester).history.value = null;
      tester.view.physicalSize = Size(width, 360);
      await tester.pumpAndSettle();
      shellWorkspace(tester).history.value = editorPage;
      await tester.pumpAndSettle();
    }

    for (final scale in [1.0, 2.0]) {
      testWidgets('a swipe takes the note away and gives the list its room, text size $scale', (
        tester,
      ) async {
        await openLow(tester, scale: scale);
        final sheet = tester.getRect(_inSheet);
        final close = tester.getRect(_close);
        await tester.dragFrom(sheet.bottomCenter - const Offset(0, 20), const Offset(0, -150));
        await tester.pumpAndSettle();
        expect(note.hitTestable(), findsNothing);
        // The list has all but the title's row.
        final shown = tester.getRect(list);
        expect(shown.top, lessThan(close.bottom + 32));
        expect(shown.bottom, moreOrLessEquals(sheet.bottom, epsilon: 10));
        expect(tester.getRect(_close), close);

        await tester.tap(_close);
        await tester.pumpAndSettle();
        expect(_inSheet, findsNothing);
      });

      for (final (words, failure) in [
        ('No earlier versions yet.', null),
        ('Try again', const BridgeError(code: 'IO', message: 'The disk didn’t answer.')),
      ]) {
        testWidgets('“$words” is in reach, text size $scale', (tester) async {
          final backend = FakeBackend();
          if (failure != null) backend.readFailures['history'] = failure;
          await openLow(tester, scale: scale, backend: backend, versions: 0);
          expect(tester.takeException(), isNull);
          await tester.ensureVisible(_said(words));
          await tester.pumpAndSettle();
          expect(_said(words).hitTestable(), findsOneWidget);
        });
      }
    }

    testWidgets('the bars of a slow read fit', (tester) async {
      final backend = FakeBackend();
      await openLow(tester, scale: 2, backend: backend);
      final history = shellWorkspace(tester).history..value = null;
      await tester.pumpAndSettle();
      final gate = backend.readGates['history'] = Completer<void>();
      history.value = editorPage;
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 500));
      expect(_said('Earlier versions of'), findsOneWidget);
      expect(
        find.descendant(of: _inSheet, matching: find.byType(Skeleton, skipOffstage: false)),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
      gate.complete();
      await tester.pumpAndSettle();
      expect(list, findsOneWidget);
    });

    // At 320 wide the note alone fills the room under the title.
    for (final width in [320.0, 740.0]) {
      testWidgets('Tab brings each version into sight, $width wide', (tester) async {
        await openLow(tester, scale: 2, width: width);
        expect(FocusManager.instance.primaryFocus!.rect, tester.getRect(_closeButton));
        for (var at = 0; at < 4; at++) {
          await press(tester, LogicalKeyboardKey.tab);
          await tester.pumpAndSettle();
          final focused = FocusManager.instance.primaryFocus!.rect;
          final room = tester.getRect(_inSheet);
          expect(room.contains(focused.topLeft), isTrue, reason: 'Tab $at');
          expect(room.contains(focused.bottomLeft), isTrue, reason: 'Tab $at');
          expect(focused.top, greaterThan(tester.getRect(_closeButton).bottom), reason: 'Tab $at');
        }
      });
    }
  });
}
