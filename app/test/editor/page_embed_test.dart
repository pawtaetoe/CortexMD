// Page embeds, `![[page]]` and `![[page#Heading]]`: typed or picked from the slash menu, shown
// read only in a bordered block that opens its page, capped with Show more, read again
// when its page changes (rebuilding that embed alone), and plain notes for a loop, too deep
// a nesting and a missing page, which can be made from there.
import 'dart:convert';

import 'package:cortexmd/src/editor/page_changes.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/editor/widgets/page_embed_block.dart';
import 'package:cortexmd/src/rust/api/page_links.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

Map<String, Object?> embed(String src) => {
  'type': 'fileEmbed',
  'attrs': {'src': src, 'name': null},
};

PageEmbed shown(String path, String title, Map<String, Object?> body, {String? heading}) =>
    PageEmbed(
      state: EmbedState.shown,
      path: path,
      title: title,
      heading: heading,
      docJson: jsonEncode(body),
    );

Finder inEmbed(Finder matching) =>
    find.descendant(of: find.byType(PageEmbedBlock), matching: matching);

void main() {
  group('putting an embed in', () {
    testWidgets('`![[` finds pages as you type, and Enter embeds the one picked', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('')]));
      await caret(tester, editor, 0, 0);

      await typeInto(tester, '!', 1);
      await typeInto(tester, '![', 2);
      await typeInto(tester, '![[', 3);
      await typeInto(tester, '![[Read', 7);
      await tester.pumpAndSettle();

      expect(editor.inlineMenu.value?.embeds, isTrue);
      expect(find.text('Embed a page'), findsWidgets);
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      expect(bodyOf(editor), doc([embed('Reading list'), p('')]));
    });

    testWidgets('Embed a page in the slash menu opens the same search', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('')]));
      await caret(tester, editor, 0, 0);

      await typeInto(tester, '/', 1);
      await typeInto(tester, '/embed', 6);
      await tester.pumpAndSettle();
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      expect(editor.inlineMenu.value?.embeds, isTrue);
      expect(editor.lineAt(0).text, '![[');
    });
  });

  group('an embed', () {
    testWidgets('shows its page read only, and its title opens it', (tester) async {
      final backend = FakeBackend()
        ..embeds['Reading list'] = shown(
          'Reading list.md',
          'Reading list',
          doc([p('Middlemarch.')]),
        );
      await openPage(tester, doc([p('Before'), embed('Reading list')]), backend: backend);

      expect(inEmbed(find.text('Middlemarch.')), findsOneWidget);
      final line = tester.widget<EditableText>(inEmbed(find.byType(EditableText)));
      expect(line.readOnly, isTrue);
      expect(backend.embedReads, [('Journal.md', 'Reading list')]);

      await tester.tap(inEmbed(find.text('Reading list')));
      await tester.pumpAndSettle();
      expect((shellWorkspace(tester).tabs.current.value as PageTarget).path, 'Reading list.md');
    });

    testWidgets('a section embed names its heading after the title', (tester) async {
      final backend = FakeBackend()
        ..embeds['Projects#Goals'] = shown(
          'Projects.md',
          'Projects',
          doc([
            node('heading', [text('Goals')], {'level': 2}),
            p('Ship it.'),
          ]),
          heading: 'Goals',
        );
      await openPage(tester, doc([embed('Projects#Goals')]), backend: backend);

      expect(inEmbed(find.text('Projects › Goals')), findsOneWidget);
      expect(inEmbed(find.text('Ship it.')), findsOneWidget);
    });

    testWidgets('a long page stops at the cap until Show more', (tester) async {
      final backend = FakeBackend()
        ..embeds['Projects'] = shown(
          'Projects.md',
          'Projects',
          doc([for (var line = 1; line <= 30; line++) p('Line $line')]),
        );
      await openPage(tester, doc([embed('Projects')]), backend: backend);

      final block = find.byType(EmbeddedRows);
      final capped = tester.getSize(
        find.ancestor(of: block, matching: find.byType(ConstrainedBox)).first,
      );
      expect(capped.height, lessThanOrEqualTo(embedCap));
      expect(find.text('Show more'), findsOneWidget);

      await tester.tap(find.text('Show more'));
      await tester.pumpAndSettle();
      expect(find.text('Show less'), findsOneWidget);
      expect(tester.getSize(block).height, greaterThan(embedCap));
    });

    testWidgets('Show more slides the line below down from where it was', (tester) async {
      final backend = FakeBackend()
        ..embeds['Projects'] = shown(
          'Projects.md',
          'Projects',
          // Past the cap, yet short enough that the line below stays on screen.
          doc([for (var line = 1; line <= 13; line++) p('Line $line')]),
        );
      await openPage(tester, doc([embed('Projects'), p('after')]), backend: backend);
      final was = tester.getTopLeft(find.text('after')).dy;
      final button = tester.getTopLeft(find.text('Show more')).dy;

      await tester.tap(find.text('Show more'));
      await tester.pump();

      // Its first frame shows both where they were, though their places are lower now.
      expect(tester.getTopLeft(find.text('after')).dy, closeTo(was, 0.5));
      expect(tester.getTopLeft(find.text('Show less')).dy, closeTo(button, 0.5));

      await tester.pump(const Duration(milliseconds: 60));
      final sliding = tester.getTopLeft(find.text('after')).dy;
      expect(sliding, greaterThan(was + 1));

      await tester.pumpAndSettle();
      final grew = tester.getSize(find.byType(EmbeddedRows)).height - embedCap;
      expect(tester.getTopLeft(find.text('after')).dy, greaterThan(sliding));
      expect(tester.getTopLeft(find.text('after')).dy - was, closeTo(grew, 1));
    });

    testWidgets('a page embedding itself says so instead of looping', (tester) async {
      await openPage(tester, doc([embed('Journal')]));

      expect(find.textContaining('is already shown above'), findsOneWidget);
    });

    testWidgets('embeds inside embeds show two deep, then a note', (tester) async {
      final backend = FakeBackend()
        ..embeds['A'] = shown('A.md', 'A', doc([p('In A'), embed('B')]))
        ..embeds['B'] = shown('B.md', 'B', doc([p('In B'), embed('C')]))
        ..embeds['C'] = shown('C.md', 'C', doc([p('In C')]));
      await openPage(tester, doc([embed('A')]), backend: backend);

      expect(find.text('In A'), findsOneWidget);
      expect(find.text('In B'), findsOneWidget);
      expect(find.text('In C'), findsNothing);
      expect(find.textContaining('too deep inside other embeds'), findsOneWidget);
    });

    testWidgets('a missing page says so, and Create page makes it', (tester) async {
      final backend = FakeBackend();
      await openPage(tester, doc([embed('New idea')]), backend: backend);

      expect(find.text('Page not found: “New idea”'), findsOneWidget);

      backend.embeds['New idea'] = shown('New idea.md', 'New idea', doc([p('')]));
      await tester.tap(find.text('Create page'));
      await tester.pumpAndSettle();

      expect(backend.namedPages, ['New idea.md']);
      expect(find.text('Page not found: “New idea”'), findsNothing);
      expect(inEmbed(find.text('New idea')), findsOneWidget);
    });
  });

  testWidgets('its page changing rebuilds that embed alone', (tester) async {
    final backend = FakeBackend()
      ..embeds['A'] = shown('A.md', 'A', doc([p('First A')]))
      ..embeds['B'] = shown('B.md', 'B', doc([p('Only B')]));
    await openPage(tester, doc([p('Top'), embed('A'), embed('B')]), backend: backend);
    expect(find.text('First A'), findsOneWidget);

    backend.embeds['A'] = shown('A.md', 'A', doc([p('Second A')]));
    final counts = BuildCounts()..start();
    PageChanges.changed(['A.md']);
    await tester.pumpAndSettle();
    counts.stop();

    expect(find.text('Second A'), findsOneWidget);
    expect(find.text('Only B'), findsOneWidget);
    expect(counts.of(PageEmbedBlock), 1);
    expect(counts.of(EmbeddedRows), 1);
    // A's one new line; none of the page's own.
    expect(counts.of(LineBody), 1);
    expect(counts.of(PageBody), 0);
    expect(backend.embedReads.where((read) => read.$2 == 'B'), hasLength(1));
  });
}
