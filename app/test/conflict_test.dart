// Conflict copies (docs/03 §2, Overlap): a save whose edits overlapped says so with Compare
// and Open copy; a copy is marked in the sidebar and names its page; Compare shows both and
// keeps one, the copy going to the Bin. The notice stays until answered, typing in a page
// deleted elsewhere goes on into the copy and that page stays gone, and leaving with a copy
// unseen says so.
import 'dart:async';
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/document.dart';
import 'package:cortexmd/src/editor/note_saver.dart';
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/inline_look.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/ui/page/conflict_compare.dart';
import 'package:cortexmd/src/ui/page/conflict_notices.dart';
import 'package:cortexmd/src/ui/kit/hands.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/editor_harness.dart';
import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/tiptap.dart';

const _copy = 'Journal.conflict-1.md';

Finder _row(String title) => find.descendant(of: find.byType(RowBody), matching: find.text(title));

Finder _titleField(String title) =>
    find.byWidgetPredicate((widget) => widget is EditableText && widget.controller.text == title);

// A diff line by what a screen reader hears of it.
Finder _spoken(String words) =>
    find.byWidgetPredicate((widget) => widget is Text && widget.semanticsLabel == words);

// A copy of Journal beside it, as a sync that overlapped leaves one; `original` null when
// Journal has gone.
FakeBackend _withCopy({bool original = true}) {
  final backend = FakeBackend();
  backend.pages['local']![_copy] = 'Journal (conflict copy)';
  backend.conflicts[_copy] = original ? 'Journal.md' : null;
  if (!original) backend.pages['local']!.remove('Journal.md');
  return backend;
}

const _deleted = 'This page was moved or deleted. What you typed was kept as a copy.';
const _leftDeleted = '“Journal” was moved or deleted. What you typed was kept as a copy.';
const _leftOverlapped =
    '“Journal” changed elsewhere while you were typing, and the changes overlapped. Your version '
    'was kept as a copy.';
final _overlapped = find.textContaining('This page changed elsewhere while you were typing');

Future<(EditorController, FakeBackend)> _opened(WidgetTester tester) =>
    openPage(tester, doc([p('Body of Journal.')]));

// Puts `words` in the page's one line, without waiting for the save.
Future<void> _type(WidgetTester tester, EditorController editor, String words) async {
  await caret(tester, editor, 0, 0);
  await typeInto(tester, words, words.length);
}

// Past the pause a save waits for.
Future<void> _pause(WidgetTester tester) async {
  await tester.pump(const Duration(seconds: 1));
  await tester.pumpAndSettle();
}

Future<void> _leave(WidgetTester tester) async {
  unawaited(shellWorkspace(tester).openPage('Reading list.md', 'Reading list'));
  await tester.pumpAndSettle();
}

Future<void> _changedElsewhere(WidgetTester tester, FakeBackend backend) async {
  backend.eventSink.add(AppEvent(name: 'vault-changed', payload: jsonEncode([editorPage])));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a save that overlapped says so, with Compare and Open copy', (tester) async {
    final backend = await pumpShell(tester);
    await tester.tap(_row('Journal'));
    await tester.pumpAndSettle();
    backend.saveConflicts.add(_copy);

    final counts = BuildCounts()..start();
    await tester.enterText(_titleField('Journal'), 'Journal 2026');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(find.textContaining('Your version was kept as a copy'), findsOneWidget);
    expect(find.text('Compare'), findsOneWidget);
    expect(find.text('Open copy'), findsOneWidget);
    // The notice's own builder shows it; the save line stays quiet, saying it once.
    expect(find.textContaining('Your edits are in'), findsNothing);
    expect(counts.of(CopyNotice), 0);
    expect(counts.of(SaveLine), 0);
    expect(counts.of(EditorView), 0);
  });

  testWidgets('Compare shows both sides and Use my copy writes the copy over the page', (
    tester,
  ) async {
    final backend = await pumpShell(tester);
    await tester.tap(_row('Journal'));
    await tester.pumpAndSettle();
    backend.saveConflicts.add(_copy);
    await tester.enterText(_titleField('Journal'), 'Journal 2026');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();

    await tester.tap(find.text('Compare'));
    await tester.pumpAndSettle();
    expect(find.text('Compare versions'), findsOneWidget);
    expect(_spoken('On the page now: Ship the calendar'), findsOneWidget);
    expect(_spoken('Your copy: Ship the calendar and the share dialog'), findsOneWidget);
    // Only the copy is the person's for sure, so only it takes a mark.
    final sheet = find.byType(ConflictCompare);
    expect(find.descendant(of: sheet, matching: find.byType(PersonMark)), findsOneWidget);
    expect(find.descendant(of: sheet, matching: find.byType(AgentMark)), findsNothing);
    expect(find.text('Underlined lines, marked +, are in your copy.'), findsOneWidget);

    final counts = BuildCounts()..start();
    await tester.tap(find.text('Use my copy'));
    await tester.pumpAndSettle();
    expect(backend.kept.single.$1, 'mine');
    expect(backend.kept.single.$3, _copy);
    expect(find.byType(ConflictCompare), findsNothing);
    expect(find.textContaining('Your version was kept as a copy'), findsNothing);
    expect(find.text('Kept your version.'), findsOneWidget);
    expect(backend.conflicts, isEmpty);
    // The page shows what was kept in place: its editor and the notice stay as they are.
    expect(counts.of(EditorView), 0);
    expect(counts.of(CopyNotice), 0);
  });

  testWidgets('a copy is marked and names its page; Compare with original… opens it', (
    tester,
  ) async {
    final backend = await pumpShell(tester, backend: _withCopy());
    expect(find.byTooltip('Conflict copy'), findsOneWidget);

    await tester.tap(_row('Journal (conflict copy)'));
    await tester.pumpAndSettle();
    expect(find.text('A copy of “Journal”, kept when edits to it overlapped.'), findsOneWidget);

    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Compare with original…'));
    await tester.pumpAndSettle();
    expect(find.text('Compare versions'), findsOneWidget);
    expect(find.text('Journal'), findsWidgets);

    await tester.tap(find.text('Keep the page'));
    await tester.pumpAndSettle();
    expect(backend.kept.single.$1, 'theirs');
    expect(backend.kept.single.$2, 'Journal.md');
    expect(_row('Journal (conflict copy)'), findsNothing);
    expect(find.text('Kept the page as it was.'), findsOneWidget);
  });

  testWidgets('a copy whose page has gone offers nothing to compare', (tester) async {
    await pumpShell(tester, backend: _withCopy(original: false));
    await tester.tap(_row('Journal (conflict copy)'));
    await tester.pumpAndSettle();
    expect(find.textContaining('The page it was kept from isn’t beside it anymore.'), findsOne);
    expect(find.text('Compare'), findsNothing);

    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    expect(find.text('Compare with original…'), findsNothing);
  });

  testWidgets('a keep refused as changed since says so and compares again', (tester) async {
    final backend = await pumpShell(tester, backend: _withCopy());
    await tester.tap(_row('Journal (conflict copy)'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Compare'));
    await tester.pumpAndSettle();

    backend.conflictFailures.add(
      const BridgeError(code: 'STALE_REV', message: 'The page changed.'),
    );
    await tester.tap(find.text('Use my copy'));
    await tester.pumpAndSettle();
    expect(find.textContaining('changed while this was open, so nothing was changed'), findsOne);
    expect(find.byType(ConflictCompare), findsOneWidget);
    expect(backend.kept, isEmpty);
  });

  group('the notice of a copy', () {
    testWidgets('stays through later saves, until Dismiss', (tester) async {
      final (editor, backend) = await _opened(tester);
      backend.saveConflicts.add(_copy);
      await _type(tester, editor, 'Mine.');
      await _pause(tester);
      expect(_overlapped, findsOneWidget);

      await _type(tester, editor, 'Typed after.');
      await _pause(tester);
      expect(backend.saved.single, contains('Typed after.'));
      expect(_overlapped, findsOneWidget);
      expect(find.text('Compare'), findsOneWidget);
      expect(find.text('Open copy'), findsOneWidget);

      await tester.tap(find.text('Dismiss'));
      await tester.pumpAndSettle();
      expect(_overlapped, findsNothing);
      await _type(tester, editor, 'And after that.');
      await _pause(tester);
      expect(_overlapped, findsNothing);
    });

    testWidgets('comes back when a later save overlaps too', (tester) async {
      final (editor, backend) = await _opened(tester);
      backend.saveConflicts.add(_copy);
      await _type(tester, editor, 'Mine.');
      await _pause(tester);
      await tester.tap(find.text('Dismiss'));
      await tester.pumpAndSettle();

      backend.saveConflicts.add(_copy);
      await _type(tester, editor, 'Mine again.');
      await _pause(tester);
      expect(_overlapped, findsOneWidget);
    });

    for (final (narrow, wide) in [(320.0, 760.0), (800.0, 2560.0)]) {
      for (final scale in [1.0, 2.0]) {
        testWidgets('fits widths from $narrow to $wide, at text size $scale', (tester) async {
          tester.platformDispatcher.textScaleFactorTestValue = scale;
          addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
          final backend = await pumpShell(tester, size: Size(narrow, 1400));
          unawaited(shellWorkspace(tester).openPage(editorPage, 'Journal'));
          await tester.pumpAndSettle();
          backend.saveConflicts.add(_copy);
          shellWorkspace(tester).pages.setProperty(editorPage, 'title', 'Mine');
          await _pause(tester);
          tester.takeException();
          for (var width = narrow; width <= wide; width += 40) {
            tester.view.physicalSize = Size(width, 1400);
            await tester.pumpAndSettle();
            // What overflows elsewhere in the window at this width isn't the notice's.
            expect('${tester.takeException()}', isNot(contains('NoticeBox')), reason: 'at $width');
            for (final label in ['Compare', 'Open copy', 'Dismiss']) {
              await tester.ensureVisible(find.text(label));
              await tester.pumpAndSettle();
              expect(find.text(label).hitTestable(), findsOneWidget, reason: '$label at $width');
            }
          }
        });
      }
    }
  });

  group('typing in a page deleted elsewhere', () {
    testWidgets('goes on into the copy, title and all', (tester) async {
      final (editor, backend) = await _opened(tester);
      backend.pages['local']!.remove(editorPage);
      await _type(tester, editor, 'Before.');
      await _pause(tester);
      expect(find.text(_deleted), findsOneWidget);

      await _type(tester, editor, 'Before and after.');
      await _pause(tester);
      expect(backend.bodies[_copy], contains('Before and after.'));
      expect(find.text(_deleted), findsOneWidget);

      final pages = shellWorkspace(tester).pages;
      final tries = backend.saveTries.length;
      pages.setProperty(editorPage, 'title', 'Journal 2026');
      await _pause(tester);
      expect(backend.saveTries, hasLength(tries + 1));
      // All of it is in the copy, so nothing is left to save.
      expect(await pages.saveAll(), isTrue);
      expect(backend.saveTries, hasLength(tries + 1));
    });

    testWidgets('is saved to the page once it is back', (tester) async {
      final (editor, backend) = await _opened(tester);
      final title = backend.pages['local']!.remove(editorPage)!;
      await _type(tester, editor, 'Before.');
      await _pause(tester);
      backend.pages['local']![editorPage] = title;
      await _type(tester, editor, 'Before and after.');
      await _pause(tester);
      expect(backend.saved.single, contains('Before and after.'));
      expect(backend.savedOver, ['rev-0']);
    });

    testWidgets('is all in the copy that Open copy shows', (tester) async {
      final (editor, backend) = await _opened(tester);
      backend.pages['local']!.remove(editorPage);
      await _type(tester, editor, 'Before.');
      await _pause(tester);
      await _type(tester, editor, 'Before and after.');
      await tester.tap(find.text('Open copy'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Before and after.', findRichText: true), findsOneWidget);
      // It was looked at, so nothing more is said.
      expect(find.textContaining('was moved or deleted'), findsNothing);
    });
  });

  // No `vault-changed` tells the app: a phone has no file watcher.
  group('a page a save found gone stays gone', () {
    Future<FakeBackend> typedInGone(WidgetTester tester) async {
      final (editor, backend) = await _opened(tester);
      backend.pages['local']!.remove(editorPage);
      await _type(tester, editor, 'Mine.');
      await _pause(tester);
      return backend;
    }

    Future<void> back(WidgetTester tester) async {
      unawaited(shellWorkspace(tester).openPage(editorPage, 'Journal'));
      await tester.pumpAndSettle();
    }

    testWidgets('once its copy was opened', (tester) async {
      final backend = await typedInGone(tester);
      await tester.tap(find.text('Open copy'));
      await tester.pumpAndSettle();
      final tries = backend.saveTries.length;
      await back(tester);
      expect(find.textContaining('Couldn’t open this page.'), findsOneWidget);
      expect(find.textContaining('Body of Journal.', findRichText: true), findsNothing);
      expect(backend.saveTries, hasLength(tries));
      expect(backend.bodies[_copy], contains('Mine.'));
    });

    testWidgets('once its notice was dismissed', (tester) async {
      await typedInGone(tester);
      await tester.tap(find.text('Dismiss'));
      await tester.pumpAndSettle();
      await _leave(tester);
      await back(tester);
      expect(find.textContaining('Couldn’t open this page.'), findsOneWidget);
    });

    testWidgets('but text its copy couldn’t take still shows', (tester) async {
      final backend = await typedInGone(tester);
      await tester.tap(find.text('Dismiss'));
      backend.saveFails = const BridgeError(code: 'IO', message: 'The disk is full.');
      final editor = shellWorkspace(tester).pages.editorOf(editorPage)!;
      await _type(tester, editor, 'Typed after.');
      await _leave(tester);
      await back(tester);
      expect(find.textContaining('Typed after.', findRichText: true), findsOneWidget);

      backend.saveFails = null;
      expect(await shellWorkspace(tester).pages.saveAll(), isTrue);
      await tester.pumpAndSettle();
      expect(backend.bodies[_copy], contains('Typed after.'));
    });

    testWidgets('until it is back', (tester) async {
      final backend = await typedInGone(tester);
      await tester.tap(find.text('Dismiss'));
      await _leave(tester);
      backend.pages['local']![editorPage] = 'Journal';
      await back(tester);
      await tester.tap(find.text('Try again'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Body of Journal.', findRichText: true), findsOneWidget);
    });
  });

  testWidgets('Compare keeps a version after the window became a phone’s', (tester) async {
    final (editor, backend) = await _opened(tester);
    backend.saveConflicts.add(_copy);
    await _type(tester, editor, 'Mine.');
    await _pause(tester);
    await tester.tap(find.text('Compare'));
    await tester.pumpAndSettle();
    tester.view.physicalSize = const Size(600, 900);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Use my copy'));
    await tester.pumpAndSettle();
    expect(backend.kept.single.$1, 'mine');
    expect(find.byType(ConflictCompare), findsNothing);
    expect(find.text('Kept your version.'), findsOneWidget);
    expect(find.textContaining('Mine.', findRichText: true), findsOneWidget);
  });

  test('a change asked for as the page closes fails, as nothing was written', () async {
    final backend = FakeBackend()..saveGate = Completer();
    final page = await backend.readPage(editorPage);
    final editor = EditorController(
      document: EditorDocument.fromJson((jsonDecode(page.docJson) as Map).cast<String, Object?>()),
      backend: backend,
      look: const NoteInlineLook(),
    );
    addTearDown(editor.dispose);
    final saver = NoteSaver(
      path: editorPage,
      page: page,
      backend: backend,
      editor: editor,
      onSaved: (_) {},
    )..setProperty('status', 'done');
    final leaving = saver.leave();
    var written = false;
    final change = saver.exclusive((_) async {
      written = true;
      return page;
    });
    final failed = expectLater(
      change,
      throwsA(isA<StateError>().having((error) => error.message, 'words', contains('closed'))),
    );
    backend.saveGate!.complete();
    await failed;
    expect(written, isFalse);
    expect((await leaving).unsaved, isNull);
    expect(backend.saved, hasLength(1));
  });

  group('a page left with a copy nobody saw says so, with Open copy:', () {
    testWidgets('deleted, and heard of before the save', (tester) async {
      final (editor, backend) = await _opened(tester);
      backend.pages['local']!.remove(editorPage);
      await _type(tester, editor, 'Mine.');
      await tester.pump(const Duration(milliseconds: 100));
      await _changedElsewhere(tester, backend);
      expect(find.textContaining('Couldn’t open this page.'), findsOneWidget);
      expect(find.text(_leftDeleted), findsOneWidget);

      await tester.tap(find.text('Open copy'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Mine.', findRichText: true), findsOneWidget);
    });

    testWidgets('deleted, and saved before it was heard of', (tester) async {
      final (editor, backend) = await _opened(tester);
      backend.pages['local']!.remove(editorPage);
      await _type(tester, editor, 'Mine.');
      await _pause(tester);
      await _changedElsewhere(tester, backend);
      expect(find.text(_leftDeleted), findsOneWidget);
    });

    testWidgets('changed in the same place as its last save', (tester) async {
      final (editor, backend) = await _opened(tester);
      backend.saveConflicts.add(_copy);
      await _type(tester, editor, 'Mine.');
      await _leave(tester);
      expect(find.text(_leftOverlapped), findsOneWidget);

      await tester.tap(find.text('Open copy'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Mine.', findRichText: true), findsOneWidget);
    });
  });

  group('a page left with a copy already seen says nothing:', () {
    testWidgets('its notice was in sight', (tester) async {
      final (editor, backend) = await _opened(tester);
      backend.saveConflicts.add(_copy);
      await _type(tester, editor, 'Mine.');
      await _pause(tester);
      await _type(tester, editor, 'Typed after.');
      await _leave(tester);
      expect(backend.saved.single, contains('Typed after.'));
      expect(find.text('Open copy'), findsNothing);
    });

    testWidgets('its notice was dismissed', (tester) async {
      final (editor, backend) = await _opened(tester);
      backend.pages['local']!.remove(editorPage);
      await _type(tester, editor, 'Mine.');
      await _pause(tester);
      await tester.tap(find.text('Dismiss'));
      await _changedElsewhere(tester, backend);
      expect(find.text('Open copy'), findsNothing);
    });
  });
}
