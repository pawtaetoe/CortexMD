// Text that couldn't be saved outlives leaving its page: it is kept, tried again, said above
// every view and shown when the page opens again; and closing the app saves first or asks.
import 'dart:async';
import 'dart:convert';
import 'dart:ui' show AppExitResponse;

import 'package:cortexmd/src/core/backend.dart';
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/updates.dart';
import 'package:cortexmd/src/state/page_actions.dart';
import 'package:cortexmd/src/state/updates.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/tiptap.dart';

const _journal = 'Journal.md';
const _full = BridgeError(
  code: 'INTERNAL',
  message: 'The disk is full. Free some space, then try again.',
);
const _inUse = BridgeError(code: 'FILE_IN_USE', message: 'Another app has this page open.');
const _notice =
    'Couldn’t save “Journal”. The disk is full. Free some space, then try again. What you typed '
    'is kept while CortexMD stays open.';
const _typed = 'An hour of writing.';

// Holds moves, to the Bin too, until `moving` completes.
class _SlowMoves extends FakeBackend {
  final moving = Completer<void>();

  @override
  Future<PageMoves> movePage(String path, {String? parent, String? side}) async {
    await moving.future;
    return super.movePage(path, parent: parent, side: side);
  }

  @override
  Future<void> binPage(String path) async {
    await moving.future;
    return super.binPage(path);
  }
}

Finder _line(String words) => find.textContaining(words, findRichText: true);

Future<void> _open(WidgetTester tester, String path, String title) async {
  unawaited(shellWorkspace(tester).openPage(path, title));
  await tester.pumpAndSettle();
}

// Puts `words` in place of the line holding `line`, without waiting for the save.
Future<void> _write(WidgetTester tester, String line, String words) async {
  await tester.tap(_line(line).last);
  await tester.pump();
  tester.testTextInput.enterText(words);
  await tester.pump();
}

// Past the pause a save waits for.
Future<void> _pause(WidgetTester tester) async {
  await tester.pump(const Duration(seconds: 1));
  await tester.pumpAndSettle();
}

// Journal typed in with every save failing as `failure`, then left for Reading list.
Future<FakeBackend> _leftUnsaved(
  WidgetTester tester, {
  BridgeError failure = _full,
  Size size = const Size(1440, 900),
}) async {
  final fake = await pumpShell(tester, size: size);
  await _open(tester, _journal, 'Journal');
  fake.saveFails = failure;
  await _write(tester, 'Body of Journal.', _typed);
  await _pause(tester);
  await _open(tester, 'Reading list.md', 'Reading list');
  return fake;
}

// What closing the window answers, once `reply` has dealt with a question it asks.
Future<AppExitResponse> _close(WidgetTester tester, {Future<void> Function()? reply}) async {
  final answer = tester.binding.handleRequestAppExit();
  await tester.pumpAndSettle();
  await reply?.call();
  await tester.pumpAndSettle();
  return answer;
}

void main() {
  group('a page left after a failed save', () {
    testWidgets('keeps its text, says so, and shows it when opened again', (tester) async {
      final backend = await _leftUnsaved(tester);
      expect(find.text(_notice), findsOneWidget);
      expect(find.text('Open the page'), findsOneWidget);
      expect(await shellWorkspace(tester).pages.saveAll(), isFalse);

      backend.saveFails = null;
      await tester.tap(find.text('Open the page'));
      await tester.pumpAndSettle();
      expect(_line(_typed), findsOneWidget);
      expect(backend.saved.single, contains(_typed));
      expect(find.text(_notice), findsNothing);
    });

    testWidgets('is tried again every 5 s and says once it is saved', (tester) async {
      final backend = await _leftUnsaved(tester);
      await tester.pump(const Duration(seconds: 6));
      expect(find.text(_notice), findsOneWidget);

      backend.saveFails = null;
      await tester.pump(const Duration(seconds: 5));
      await tester.pumpAndSettle();
      expect(backend.saved.single, contains(_typed));
      expect(find.text('Saved “Journal”.'), findsOneWidget);
      expect(find.text(_notice), findsNothing);
      await _open(tester, _journal, 'Journal');
      expect(_line(_typed), findsOneWidget);
      expect(backend.saved, hasLength(1));
    });

    testWidgets('is saved at once by Try again', (tester) async {
      final backend = await _leftUnsaved(tester);
      await tester.tap(find.text('Try again'));
      await tester.pumpAndSettle();
      expect(find.text(_notice), findsOneWidget);

      backend.saveFails = null;
      await tester.tap(find.text('Try again'));
      await tester.pump();
      await tester.pump();
      expect(backend.saved.single, contains(_typed));
      await tester.pumpAndSettle();
      expect(find.text(_notice), findsNothing);
    });

    testWidgets('is saved over the note it was typed over, not a newer one read since', (
      tester,
    ) async {
      final backend = await _leftUnsaved(tester);
      backend.revs[_journal] = 'rev-from-sync';
      backend.eventSink.add(AppEvent(name: 'vault-changed', payload: jsonEncode([_journal])));
      await tester.pumpAndSettle();

      backend.saveFails = null;
      await _open(tester, _journal, 'Journal');
      expect(_line(_typed), findsOneWidget);
      expect(backend.savedOver, ['rev-0']);
    });

    testWidgets('is saved once another program lets the file go', (tester) async {
      final backend = await _leftUnsaved(tester, failure: _inUse);
      await tester.pump(const Duration(seconds: 3));
      expect(backend.saved, isEmpty);

      backend.saveFails = null;
      await tester.pump(const Duration(seconds: 5));
      await tester.pumpAndSettle();
      expect(backend.saved.single, contains(_typed));
    });

    testWidgets('keeps a title typed too, which a change elsewhere doesn’t undo', (tester) async {
      final backend = await pumpShell(tester);
      await _open(tester, _journal, 'Journal');
      backend.saveFails = _full;
      final title = find.byWidgetPredicate(
        (widget) => widget is EditableText && widget.controller.text == 'Journal',
      );
      await tester.enterText(title, 'Journal 2026');
      await _pause(tester);
      await _open(tester, 'Reading list.md', 'Reading list');
      expect(find.textContaining('Couldn’t save “Journal 2026”.'), findsOneWidget);
      await _open(tester, _journal, 'Journal');
      backend.revs[_journal] = 'rev-from-sync';
      backend.eventSink.add(AppEvent(name: 'vault-changed', payload: jsonEncode([_journal])));
      await tester.pumpAndSettle();
      expect(
        find.byWidgetPredicate(
          (widget) => widget is EditableText && widget.controller.text == 'Journal 2026',
        ),
        findsOneWidget,
      );
    });

    testWidgets('opens on its text even when the page can’t be read any more', (tester) async {
      final backend = await _leftUnsaved(tester);
      backend.pages['local']!.remove(_journal);
      backend.eventSink.add(AppEvent(name: 'vault-changed', payload: jsonEncode([_journal])));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Open the page'));
      await tester.pumpAndSettle();
      expect(_line(_typed), findsOneWidget);
    });

    testWidgets('is one of three listed when more fail', (tester) async {
      final backend = await pumpShell(tester);
      final titles = backend.pages['local']!.entries.take(5).toList();
      backend.saveFails = _full;
      for (final MapEntry(key: path, value: title) in titles) {
        await _open(tester, path, title);
        await _write(tester, 'Body of $title.', 'Changed $title');
        await _pause(tester);
      }
      expect(find.textContaining('What you typed is kept'), findsNWidgets(3));
      expect(find.text('and 2 more pages that aren’t saved'), findsOneWidget);
    });
  });

  group('kept text whose page changed elsewhere', () {
    testWidgets('goes to a copy where the changes overlap, and says so', (tester) async {
      final backend = await _leftUnsaved(tester);
      backend
        ..saveConflicts.add('Journal.conflict-1.md')
        ..saveFails = null;
      await tester.pump(const Duration(seconds: 5));
      await tester.pumpAndSettle();
      expect(
        find.text(
          '“Journal” changed elsewhere before your text could be saved. Your version was kept as '
          'a copy.',
        ),
        findsOneWidget,
      );
      expect(find.text(_notice), findsNothing);
      await tester.tap(find.text('Open copy'));
      await tester.pumpAndSettle();
      expect(_line(_typed), findsOneWidget);
    });

    testWidgets('says so in words that fit a phone at twice the text size', (tester) async {
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final backend = await _leftUnsaved(tester, size: const Size(390, 844));
      backend
        ..saveConflicts.add('Journal.conflict-1.md')
        ..saveFails = null;
      await tester.pump(const Duration(seconds: 5));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      final words = tester.getRect(find.textContaining('changed elsewhere before'));
      expect(words.top, greaterThanOrEqualTo(0));
      expect(find.text('Open copy').hitTestable(), findsOneWidget);
    });

    testWidgets('goes to a copy when the page was deleted, which no longer opens', (tester) async {
      final backend = await _leftUnsaved(tester);
      backend.pages['local']!.remove(_journal);
      backend.saveFails = null;
      await tester.pump(const Duration(seconds: 5));
      await tester.pumpAndSettle();
      expect(
        find.text('“Journal” was moved or deleted. What you typed was kept as a copy.'),
        findsOneWidget,
      );
      await _open(tester, _journal, 'Journal');
      expect(_line(_typed), findsNothing);
      await tester.tap(find.text('Open copy'));
      await tester.pumpAndSettle();
      expect(_line(_typed), findsOneWidget);
    });
  });

  group('what would lose kept text is refused:', () {
    const refused =
        'Couldn’t save what you typed in Journal, so nothing changed. Your edits are still there.';

    testWidgets('moving its page to the Bin', (tester) async {
      final backend = await _leftUnsaved(tester);
      unawaited(shellWorkspace(tester).binPage(_journal));
      await tester.pumpAndSettle();
      expect(find.text(refused), findsOneWidget);
      expect(backend.pages['local'], contains(_journal));
    });

    testWidgets('moving its page into another', (tester) async {
      final backend = await _leftUnsaved(tester);
      unawaited(shellWorkspace(tester).movePage(_journal, parent: 'Reading list.md'));
      await tester.pumpAndSettle();
      expect(find.text(refused), findsOneWidget);
      expect(backend.pages['local'], contains(_journal));
    });

    testWidgets('switching vaults', (tester) async {
      await _leftUnsaved(tester);
      var opened = false;
      await expectLater(
        shellWorkspace(tester).switchVault(() async => opened = true),
        throwsA(isA<BridgeError>().having((error) => error.code, 'code', 'NOT_SAVED')),
      );
      expect(opened, isFalse);
      await tester.pumpAndSettle();
    });
  });

  testWidgets('a page typed in moments ago is saved before it moves', (tester) async {
    final backend = await pumpShell(tester);
    await _open(tester, _journal, 'Journal');
    await _write(tester, 'Body of Journal.', _typed);
    unawaited(shellWorkspace(tester).movePage(_journal, parent: 'Reading list.md'));
    await tester.pumpAndSettle();
    expect(backend.saveTries.first, (_journal, 'rev-0'));
    expect(backend.saved.single, contains(_typed));
    expect(backend.pages['local'], isNot(contains('Journal.conflict-1.md')));
  });

  group('typed while its page goes, it is kept in a copy, without blaming someone else:', () {
    for (final (name, go) in <(String, Future<void> Function(Workspace))>[
      ('moved', (workspace) => workspace.movePage(_journal, parent: 'Reading list.md')),
      ('to the Bin', (workspace) => workspace.binPage(_journal)),
    ]) {
      testWidgets(name, (tester) async {
        final backend = _SlowMoves();
        await pumpShell(tester, backend: backend);
        await _open(tester, _journal, 'Journal');
        final workspace = shellWorkspace(tester);
        unawaited(go(workspace));
        await tester.pump();
        await _write(tester, 'Body of Journal.', _typed);
        backend.moving.complete();
        await tester.pumpAndSettle();
        expect(backend.bodies['Journal.conflict-1.md'], contains(_typed));
        final said = [for (final notice in workspace.notices.shown.value) notice.words];
        expect(
          said,
          contains('“Journal” was moved or deleted. What you typed was kept as a copy.'),
        );
      });
    }
  });

  testWidgets('Undo of a move to another side says where what was typed since is', (tester) async {
    final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
    await _open(tester, _journal, 'Journal');
    unawaited(shellWorkspace(tester).movePage(_journal, side: 'server'));
    await tester.pumpAndSettle();
    backend.saveMerges.add(jsonEncode(doc([p(_typed)])));
    await _write(tester, 'Body of Journal.', _typed);
    await tester.tap(find.text('Undo'));
    await tester.pumpAndSettle();

    expect(backend.bodies['server:Journal.md'], contains(_typed));
    expect(backend.binned['server']!.single.path, 'server:Journal.md');
    expect(_line('Body of Journal.'), findsOneWidget);
    expect(
      find.text('Moved Journal back. Anything changed since the move is in the Synced Bin.'),
      findsOneWidget,
    );
  });

  group('a save running as the page is left', () {
    // Journal with a save of "First" held, then "First and second" typed.
    Future<FakeBackend> typedDuringSave(WidgetTester tester) async {
      final backend = await pumpShell(tester);
      await _open(tester, _journal, 'Journal');
      backend.saveGate = Completer();
      await _write(tester, 'Body of Journal.', 'First');
      await tester.pump(const Duration(seconds: 1));
      expect(backend.saveTries, hasLength(1));
      tester.testTextInput.enterText('First and second');
      await tester.pump();
      return backend;
    }

    testWidgets('is followed by one of what was typed meanwhile', (tester) async {
      final backend = await typedDuringSave(tester);
      await _open(tester, 'Reading list.md', 'Reading list');
      backend.saveGate!.complete();
      await tester.pumpAndSettle();
      expect(backend.saved.last, contains('First and second'));
      expect(backend.savedOver, ['rev-0', 'rev-1']);
    });

    testWidgets('and failing keeps all of it', (tester) async {
      final backend = await typedDuringSave(tester);
      await _open(tester, 'Reading list.md', 'Reading list');
      backend
        ..saveFails = _full
        ..saveGate!.complete();
      await tester.pumpAndSettle();
      expect(find.text(_notice), findsOneWidget);
      await _open(tester, _journal, 'Journal');
      expect(_line('First and second'), findsOneWidget);
    });

    testWidgets('is waited for by what must not go on without it', (tester) async {
      final backend = await typedDuringSave(tester);
      await _open(tester, 'Reading list.md', 'Reading list');
      final saved = shellWorkspace(tester).pages.saveAll();
      backend
        ..saveFails = _full
        ..saveGate!.complete();
      await tester.pumpAndSettle();
      expect(await saved, isFalse);
    });

    testWidgets('puts all of it in the copy when the changes overlap', (tester) async {
      final backend = await typedDuringSave(tester);
      backend.saveConflicts.addAll(['Journal.conflict-1.md', 'Journal.conflict-1.md']);
      backend.saveGate!.complete();
      await tester.pumpAndSettle();
      expect(find.textContaining('Your version was kept as a copy'), findsOneWidget);
      expect(backend.bodies['Journal.conflict-1.md'], contains('First and second'));
    });

    testWidgets('goes to a copy without touching the editor that closed', (tester) async {
      final backend = await pumpShell(tester);
      await _open(tester, _journal, 'Journal');
      backend.saveConflicts.add('Journal.conflict-1.md');
      await _write(tester, 'Body of Journal.', _typed);
      await _open(tester, 'Reading list.md', 'Reading list');
      expect(tester.takeException(), isNull);
      expect(backend.bodies['Journal.conflict-1.md'], contains(_typed));
      await _open(tester, _journal, 'Journal');
      expect(_line('Body of Journal.'), findsOneWidget);
    });
  });

  testWidgets('a page opened while its text is tried again waits for that try', (tester) async {
    final backend = await _leftUnsaved(tester);
    backend
      ..saveFails = null
      ..saveGate = Completer();
    await tester.pump(const Duration(seconds: 5));
    final tries = backend.saveTries.length;
    unawaited(shellWorkspace(tester).openPage(_journal, 'Journal'));
    await tester.pump(const Duration(milliseconds: 300));
    expect(_line('Body of Journal.'), findsNothing);

    // The page as that save leaves it.
    backend.bodies[_journal] = jsonEncode(doc([p(_typed)]));
    backend.saveGate!.complete();
    await tester.pumpAndSettle();
    expect(_line(_typed), findsOneWidget);
    // Typed once, so written once.
    expect(backend.saveTries, hasLength(tries));
    expect(backend.saved, hasLength(1));
  });

  testWidgets('a page in two tabs keeps its unsaved text as they switch', (tester) async {
    final backend = await pumpShell(tester);
    await _open(tester, _journal, 'Journal');
    backend.saveFails = _full;
    await _write(tester, 'Body of Journal.', _typed);
    await _pause(tester);
    unawaited(shellWorkspace(tester).openInNewTab(_journal, 'Journal'));
    await tester.pumpAndSettle();
    expect(_line(_typed), findsOneWidget);
    expect(find.text(_notice), findsOneWidget);
    expect(find.text('Open the page'), findsNothing);
  });

  group('a window made as narrow as a phone, whose page gets a new editor,', () {
    // Journal's failed text in the editor that closed, whose last save is held.
    Future<FakeBackend> narrowed(WidgetTester tester) async {
      final backend = await pumpShell(tester);
      await _open(tester, _journal, 'Journal');
      backend.saveFails = _full;
      await _write(tester, 'Body of Journal.', _typed);
      await _pause(tester);
      backend.saveGate = Completer();
      tester.view.physicalSize = const Size(390, 844);
      await tester.pump();
      await tester.pump();
      expect(_line('Body of Journal.'), findsOneWidget);
      return backend;
    }

    testWidgets('shows the unsaved text in it', (tester) async {
      final backend = await narrowed(tester);
      backend.saveGate!.complete();
      await tester.pumpAndSettle();
      expect(_line(_typed), findsOneWidget);
      expect(find.text(_notice), findsOneWidget);
      expect(find.text('Open the page'), findsNothing);

      backend.saveFails = null;
      await tester.tap(find.text('Try again'));
      await tester.pumpAndSettle();
      expect(backend.saved.single, contains(_typed));
      expect(_line(_typed), findsOneWidget);
    });

    testWidgets('saves both texts, each over its own note, once typed in too', (tester) async {
      final backend = await narrowed(tester);
      await _write(tester, 'Body of Journal.', 'Typed on the phone.');
      backend.saveGate!.complete();
      await _pause(tester);
      expect(_line('Typed on the phone.'), findsOneWidget);
      expect(await shellWorkspace(tester).pages.saveAll(), isFalse);

      backend.saveFails = null;
      await tester.pump(const Duration(seconds: 6));
      await tester.pumpAndSettle();
      expect(await shellWorkspace(tester).pages.saveAll(), isTrue);
      expect(backend.saved, contains(contains(_typed)));
      expect(backend.saved, contains(contains('Typed on the phone.')));
      expect(backend.savedOver, ['rev-0', 'rev-0']);
    });
  });

  testWidgets('text put back as it was says nothing, and later text is still saved', (
    tester,
  ) async {
    final backend = await pumpShell(tester);
    await _open(tester, _journal, 'Journal');
    backend.saveFails = _inUse;
    await _write(tester, 'Body of Journal.', _typed);
    await _pause(tester);
    expect(find.textContaining('Another app has this page open.'), findsOneWidget);

    tester.testTextInput.enterText('Body of Journal.');
    await tester.pump();
    expect(await shellWorkspace(tester).pages.saveAll(), isTrue);
    await tester.pumpAndSettle();
    expect(find.textContaining('Another app has this page open.'), findsNothing);

    backend.saveFails = null;
    tester.testTextInput.enterText('Later text.');
    await _pause(tester);
    expect(backend.saved.single, contains('Later text.'));
  });

  testWidgets('a hidden app saves what was typed', (tester) async {
    final backend = await pumpShell(tester);
    await _open(tester, _journal, 'Journal');
    await _write(tester, 'Body of Journal.', _typed);
    addTearDown(() => tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed));
    tester.binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    await tester.idle();
    expect(backend.saved.single, contains(_typed));
  });

  group('closing the window', () {
    testWidgets('saves what was typed a moment ago, and closes', (tester) async {
      final backend = await pumpShell(tester);
      await _open(tester, _journal, 'Journal');
      await _write(tester, 'Body of Journal.', _typed);
      await tester.pump(const Duration(milliseconds: 100));
      expect(await _close(tester), AppExitResponse.exit);
      expect(backend.saved.single, contains(_typed));
    });

    testWidgets('saves letters that arrive while it saves', (tester) async {
      final backend = await pumpShell(tester);
      await _open(tester, _journal, 'Journal');
      backend.saveGate = Completer();
      await _write(tester, 'Body of Journal.', 'Closed at');
      final answer = tester.binding.handleRequestAppExit();
      await tester.pump();
      tester.testTextInput.enterText('Closed at once.');
      await tester.pump();
      backend.saveGate!.complete();
      await tester.pumpAndSettle();
      expect(await answer, AppExitResponse.exit);
      expect(backend.saved.last, contains('Closed at once.'));
    });

    testWidgets('asks when some of it can’t be saved', (tester) async {
      await _leftUnsaved(tester);
      final stayed = await _close(
        tester,
        reply: () async {
          expect(find.text('Close without saving?'), findsOneWidget);
          expect(
            find.text(
              '“Journal” isn’t saved: The disk is full. Free some space, then try again. If you '
              'close CortexMD now, what you typed there is lost.',
            ),
            findsOneWidget,
          );
          await tester.tap(find.text('Cancel'));
        },
      );
      expect(stayed, AppExitResponse.cancel);
      expect(find.text(_notice), findsOneWidget);

      final closed = await _close(tester, reply: () => tester.tap(find.text('Close anyway')));
      expect(closed, AppExitResponse.exit);
    });

    testWidgets('names several pages', (tester) async {
      final backend = await _leftUnsaved(tester);
      await _write(tester, 'Body of Reading list.', 'Changed');
      await _close(
        tester,
        reply: () async {
          expect(
            find.text(
              '2 pages aren’t saved: “Journal” and “Reading list”. If you close CortexMD now, what '
              'you typed there is lost.',
            ),
            findsOneWidget,
          );
          await tester.tap(find.text('Cancel'));
        },
      );
      expect(backend.saved, isEmpty);
    });

    testWidgets('asks once, and doesn’t wait for a folder that never answers', (tester) async {
      final backend = await pumpShell(tester);
      await _open(tester, _journal, 'Journal');
      backend.saveGate = Completer();
      await _write(tester, 'Body of Journal.', _typed);
      final answers = [
        tester.binding.handleRequestAppExit(),
        tester.binding.handleRequestAppExit(),
      ];
      await tester.pump(const Duration(seconds: 2));
      expect(find.text('Close without saving?'), findsNothing);
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(find.text('Close without saving?'), findsOneWidget);
      expect(find.textContaining('“Journal” isn’t saved yet.'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(await Future.wait(answers), everyElement(AppExitResponse.cancel));
      expect(find.text('Close without saving?'), findsNothing);
      backend.saveGate!.complete();
      await tester.pumpAndSettle();
      expect(backend.saved.single, contains(_typed));
    });
  });

  testWidgets('Restart to update asks too, and Cancel keeps the app and the text', (tester) async {
    final backend = FakeBackend()
      ..updates.offer = const UpdateOffer(version: '9.0.0', releasePage: 'x', installsHere: true);
    tester.view
      ..physicalSize = const Size(1440, 900)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await pumpShell(tester, backend: backend, updates: (Backend it) => UpdateController(it));
    await tester.pump(const Duration(seconds: 10));
    await tester.pumpAndSettle();
    await _open(tester, _journal, 'Journal');
    backend.saveFails = _full;
    await _write(tester, 'Body of Journal.', _typed);
    await _pause(tester);

    await tester.tap(find.text('Restart to update'));
    await tester.pumpAndSettle();
    expect(find.text('Close without saving?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(backend.updates.installs, 0);
    expect(_line(_typed), findsOneWidget);
  });

  group('the notice', () {
    FakeBackend longPage() => FakeBackend()
      ..bodies[_journal] = jsonEncode(
        doc([p('Body of Journal.'), for (var line = 0; line < 60; line++) p('Line $line')]),
      );

    Future<void> failScrolled(WidgetTester tester, Size size, double text) async {
      tester.platformDispatcher.textScaleFactorTestValue = text;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final backend = await pumpShell(tester, backend: longPage(), size: size);
      await _open(tester, _journal, 'Journal');
      backend.saveFails = _full;
      await _write(tester, 'Body of Journal.', _typed);
      await _pause(tester);
      await tester.drag(find.byType(EditorView), const Offset(0, -9000));
      await tester.pumpAndSettle();
    }

    // Shown whole: no line cut, and in reach within its own scrolling.
    Future<void> expectWhole(WidgetTester tester, double width) async {
      final words = find.text(_notice);
      expect(words, findsOneWidget, reason: 'at $width');
      expect(
        words.hitTestable(at: const Alignment(-0.9, -0.9)),
        findsOneWidget,
        reason: 'at $width',
      );
      final paragraph = tester.renderObject<RenderBox>(words);
      expect(paragraph.size.width, lessThanOrEqualTo(width - Space.xl), reason: 'at $width');
      await tester.ensureVisible(find.text('Try again'));
      await tester.pumpAndSettle();
      expect(find.text('Try again').hitTestable(), findsOneWidget, reason: 'at $width');
    }

    for (final text in [1.0, 2.0]) {
      testWidgets('stays in sight on a phone with the page scrolled, at text size $text', (
        tester,
      ) async {
        await failScrolled(tester, const Size(390, 844), text);
        expect(tester.takeException(), isNull);
        await expectWhole(tester, 390);
      });

      testWidgets('fits every width from 320 to 2560, at text size $text', (tester) async {
        await failScrolled(tester, const Size(320, 844), text);
        tester.takeException();
        for (var width = 320.0; width <= 2560; width += 80) {
          tester.view.physicalSize = Size(width, 844);
          await tester.pumpAndSettle();
          // What overflows elsewhere in the window at this width isn't the notice's.
          final error = tester.takeException();
          expect('$error', isNot(contains('NoticeBox')), reason: 'at $width');
          final top = find.ancestor(of: find.text(_notice), matching: find.byType(Scrollable));
          tester.state<ScrollableState>(top.first).position.jumpTo(0);
          await tester.pumpAndSettle();
          await expectWhole(tester, width);
        }
      });
    }
  });
}
