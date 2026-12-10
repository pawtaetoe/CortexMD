// Conflict copies (docs/03 §2, Overlap): a save whose edits overlapped says so with Compare
// and Open copy; a copy is marked in the sidebar and names its page; Compare shows both and
// keeps one, the copy going to the Bin.
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/ui/page/conflict_compare.dart';
import 'package:cortexmd/src/ui/page/conflict_notices.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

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
}
