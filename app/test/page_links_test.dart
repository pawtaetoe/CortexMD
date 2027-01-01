// A page's foot: Linked from, and Pages that mention it with each sentence, Link it with Undo,
// and Link all after asking how many pages change (docs/03 §4).
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/rust/api/page_links.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/state/page_links.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/page/page_links_footer.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

MentioningPage page(String path, String title, List<Mention> mentions, {int more = 0}) =>
    MentioningPage(path: path, title: title, rev: 'r-$title', mentions: mentions, more: more);

Mention mention(int start, String before, String name, String after) =>
    Mention(line: 3, start: start, before: before, name: name, after: after);

Future<FakeBackend> openJournal(WidgetTester tester, FakeBackend backend) async {
  await pumpShell(tester, backend: backend);
  await tester.tap(find.text('Journal'));
  await tester.pumpAndSettle();
  final lines = find.descendant(of: find.byType(EditorView), matching: find.byType(Scrollable));
  await tester.scrollUntilVisible(find.byType(PageLinksFooter), 200, scrollable: lines.first);
  await tester.pumpAndSettle();
  return backend;
}

// Opens or closes Pages that mention it.
Future<void> toggleMentions(WidgetTester tester) async {
  await tester.ensureVisible(find.text('Pages that mention it'));
  await tester.tap(find.text('Pages that mention it'));
  await tester.pumpAndSettle();
}

Finder inFoot(Finder matching) =>
    find.descendant(of: find.byType(PageLinksFooter), matching: matching);

void main() {
  testWidgets('the foot lists the pages linking here and the sentences naming this page', (
    tester,
  ) async {
    final backend = FakeBackend()
      ..linking['Journal.md'] = [
        const LinkingPage(path: 'Projects.md', title: 'Projects', snippet: 'See [[Journal]].'),
      ]
      ..mentioning['Journal.md'] = [
        page('Reading list.md', 'Reading list', [
          mention(16, 'Note it in the ', 'journal', ' tonight.'),
        ], more: 2),
      ];
    await openJournal(tester, backend);
    await toggleMentions(tester);

    expect(inFoot(find.text('Linked from')), findsOneWidget);
    expect(inFoot(find.text('Projects')), findsOneWidget);
    expect(inFoot(find.text('See [[Journal]].')), findsOneWidget);
    expect(
      inFoot(find.text('Note it in the journal tonight.', findRichText: true)),
      findsOneWidget,
    );
    expect(inFoot(find.text('2 more mentions on this page')), findsOneWidget);
    final sentence = tester.widget<Text>(
      inFoot(
        find.byWidgetPredicate(
          (widget) =>
              widget is Text && widget.textSpan?.toPlainText() == 'Note it in the journal tonight.',
        ),
      ),
    );
    final name = (sentence.textSpan! as TextSpan).children![1] as TextSpan;
    expect(name.style!.backgroundColor, Palette.light.selected);

    await tester.tap(inFoot(find.text('Projects')));
    await tester.pumpAndSettle();
    expect(find.text('Body of Projects.'), findsOneWidget);
  });

  testWidgets('mentions are folded at first, and Link all shows only with them', (tester) async {
    final semantics = tester.ensureSemantics();
    final backend = FakeBackend()
      ..mentioning['Journal.md'] = [
        page('Reading list.md', 'Reading list', [mention(16, 'In the ', 'journal', '.')]),
        page('Projects.md', 'Projects', [mention(4, 'My ', 'Journal', ' page.')]),
      ];
    await openJournal(tester, backend);

    void expectOpen(bool open) {
      final shown = open ? findsOneWidget : findsNothing;
      expect(inFoot(find.text('Reading list')), shown);
      expect(find.text('Link all'), shown);
      expect(find.text('Link it'), open ? findsNWidgets(2) : findsNothing);
      expect(
        tester.getSemantics(find.text('Pages that mention it')),
        isSemantics(isButton: true, isHeader: true, hasExpandedState: true, isExpanded: open),
      );
    }

    expect(inFoot(find.text('2')), findsOneWidget);
    expectOpen(false);
    await toggleMentions(tester);
    expectOpen(true);
    await toggleMentions(tester);
    expectOpen(false);
    semantics.dispose();
  });

  testWidgets('open mentions stay open when read again, and fold when the page is opened anew', (
    tester,
  ) async {
    final backend = FakeBackend()
      ..mentioning['Journal.md'] = [
        page('Reading list.md', 'Reading list', [mention(16, 'In the ', 'journal', '.')]),
      ];
    await openJournal(tester, backend);
    await toggleMentions(tester);

    backend.mentioning['Journal.md']!.add(
      page('Projects.md', 'Projects', [mention(4, 'My ', 'Journal', ' page.')]),
    );
    await tester.widget<PageLinksFooter>(find.byType(PageLinksFooter)).links.load();
    await tester.pumpAndSettle();
    expect(find.text('Link it'), findsNWidgets(2));

    await tester.tap(inFoot(find.text('Projects')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Journal').first);
    await tester.pumpAndSettle();
    expect(find.text('Pages that mention it'), findsOneWidget);
    expect(find.text('Link it'), findsNothing);
  });

  testWidgets('the folded line and its list fit a small phone at twice the text size', (
    tester,
  ) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final links = PageLinks(
      backend: FakeBackend()
        ..mentioning['Journal.md'] = [
          page('Reading list.md', 'Reading list', [
            mention(16, 'Note it in the ', 'journal', ' tonight.'),
          ]),
        ],
      path: 'Journal.md',
      title: ValueNotifier('Journal'),
    );
    addTearDown(links.dispose);
    tester.view
      ..physicalSize = const Size(320, 640)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(child: PageLinksFooter(links: links, editable: true)),
        ),
      ),
    );
    await tester.pumpAndSettle();

    final line = find.ancestor(
      of: find.text('Pages that mention it'),
      matching: find.byType(Pressable),
    );
    expect(tester.getSize(line).height, greaterThanOrEqualTo(44));
    expect(tester.takeException(), isNull);
    await toggleMentions(tester);
    for (final words in ['Link all', 'Link it']) {
      await tester.ensureVisible(find.text(words));
      await tester.pumpAndSettle();
      expect(find.text(words).hitTestable(), findsOneWidget);
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('with none, the foot shows nothing', (tester) async {
    await openJournal(tester, FakeBackend());

    expect(find.text('Linked from'), findsNothing);
    expect(find.text('Pages that mention it'), findsNothing);
    expect(find.text('Link all'), findsNothing);
  });

  testWidgets('a part with no pages is left out', (tester) async {
    final backend = FakeBackend()
      ..linking['Journal.md'] = [
        const LinkingPage(path: 'Projects.md', title: 'Projects', snippet: 'See [[Journal]].'),
      ];
    await openJournal(tester, backend);

    expect(inFoot(find.text('Linked from')), findsOneWidget);
    expect(find.text('Pages that mention it'), findsNothing);
  });

  testWidgets('Link it links that mention, rebuilding no line, and Undo puts it back', (
    tester,
  ) async {
    final backend = FakeBackend()
      ..mentioning['Journal.md'] = [
        page('Reading list.md', 'Reading list', [mention(16, 'Note it in the ', 'journal', '.')]),
      ];
    await openJournal(tester, backend);
    await toggleMentions(tester);

    final counts = BuildCounts()..start();
    await tester.tap(find.text('Link it'));
    await tester.pumpAndSettle();
    counts.stop();

    expect(backend.linkedMentions, [('Reading list.md', 'r-Reading list', 16, 'Journal.md')]);
    expect(find.text('Pages that mention it'), findsNothing);
    expect(find.text('Linked “journal” on Reading list.'), findsOneWidget);
    expect(counts.of(LineBody), 0);
    expect(counts.of(PageBody), 0);

    await tester.tap(find.text('Undo'));
    await tester.pumpAndSettle();
    expect(backend.undoneLinks.single.path, 'Reading list.md');
  });

  testWidgets('Link all asks first, naming how many pages change', (tester) async {
    final backend = FakeBackend()
      ..mentioning['Journal.md'] = [
        page('Reading list.md', 'Reading list', [mention(16, 'In the ', 'journal', '.')]),
        page('Projects.md', 'Projects', [mention(4, 'My ', 'Journal', ' page.')]),
      ];
    await openJournal(tester, backend);
    await toggleMentions(tester);

    await tester.tap(find.text('Link all'));
    await tester.pumpAndSettle();
    expect(find.text('Link every mention?'), findsOneWidget);
    expect(find.textContaining('2 pages will change'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(backend.linkedAll, isEmpty);

    await tester.tap(find.text('Link all'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Link 2 pages'));
    await tester.pumpAndSettle();

    expect(backend.linkedAll, ['Journal.md']);
    expect(find.text('Linked mentions of “Journal” on 2 pages.'), findsOneWidget);
    expect(find.text('Pages that mention it'), findsNothing);
  });

  testWidgets('Link all says when mentions are left or none could be linked', (tester) async {
    final backend = FakeBackend()
      ..unlinkable.add('Projects.md')
      ..mentioning['Journal.md'] = [
        page('Reading list.md', 'Reading list', [mention(16, 'In the ', 'journal', '.')]),
        page('Projects.md', 'Projects', [mention(4, 'My ', 'Journal', ' page.')]),
      ];
    await openJournal(tester, backend);
    await toggleMentions(tester);

    await tester.tap(find.text('Link all'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Link 2 pages'));
    await tester.pumpAndSettle();
    expect(
      find.text('Linked mentions of “Journal” on 1 page. Some are left in the list.'),
      findsOneWidget,
    );

    await tester.tap(find.text('Link all'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Link 1 page'));
    await tester.pumpAndSettle();
    expect(find.text('No mention of “Journal” could be linked.'), findsOneWidget);
    expect(inFoot(find.text('Projects')), findsOneWidget);
  });

  testWidgets('a page that can\'t be edited lists mentions without Link it', (tester) async {
    final backend = FakeBackend()
      ..rights['Journal.md'] = const PageRights(access: EditAccess.read, startsThreads: false)
      ..mentioning['Journal.md'] = [
        page('Reading list.md', 'Reading list', [mention(16, 'In the ', 'journal', '.')]),
      ];
    await openJournal(tester, backend);
    await toggleMentions(tester);

    expect(find.text('In the journal.', findRichText: true), findsOneWidget);
    expect(find.text('Link it'), findsNothing);
    expect(find.text('Link all'), findsNothing);
  });
}
