// The sidebar's full-text search (React's Sidebar SearchResults and useNoteSearch): pages whose
// text matches, each with where it sits and the words around the match, a moment after the
// last keystroke.
import 'package:cortexmd/src/state/sidebar_search.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart' show Palette;
import 'package:cortexmd/src/ui/sidebar/search_results.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

final _box = find.widgetWithText(TextField, 'Search pages · Ctrl+K');

Future<void> _search(WidgetTester tester, String query) async {
  await tester.enterText(_box, query);
  await tester.pump(searchDelay);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a match in a page’s text shows with its snippet and where it sits', (tester) async {
    await pumpShell(tester);
    // "Body of Editor spike." is the page's text; its title has no "body".
    await _search(tester, 'body of editor');

    expect(find.byType(SearchResultRow), findsOneWidget);
    expect(find.text('Editor spike'), findsOneWidget);
    expect(find.text('Projects · Body of Editor spike.'), findsOneWidget);
    expect(find.byType(TreeRowTile), findsNothing);
  });

  testWidgets('the words matched are semi-bold on the selected fill', (tester) async {
    await pumpShell(tester);
    await _search(tester, 'editor');
    final title = tester.widget<Text>(find.text('Editor spike')).textSpan! as TextSpan;
    final spans = title.children!.cast<TextSpan>();
    expect([for (final span in spans) span.text], ['Editor', ' spike']);
    expect(spans.first.style!.fontWeight, FontWeight.w600);
    expect(spans.first.style!.backgroundColor, Palette.light.selected);
    expect(spans.last.style, isNull);
  });

  testWidgets('at 200% text the box’s hint shows whole', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await pumpShell(tester);
    final box = find.widgetWithText(TextField, 'Search pages');
    final hint = find.descendant(of: box, matching: find.text('Search pages'));
    expect(tester.renderObject<RenderParagraph>(hint).didExceedMaxLines, isFalse);
    expect(tester.getRect(hint).bottom, lessThanOrEqualTo(tester.getRect(box).bottom));
  });

  testWidgets('with two sides, each result names its side', (tester) async {
    await pumpShell(tester, backend: FakeBackend(paired: true));
    await _search(tester, 'roadmap');
    expect(find.text('Synced · Body of Roadmap.'), findsOneWidget);
  });

  testWidgets('a result opens its page, and clearing the box brings the trees back', (
    tester,
  ) async {
    await pumpShell(tester);
    await _search(tester, 'reading');
    await tester.tap(find.text('Reading list'));
    await tester.pumpAndSettle();
    expect(find.text('Body of Reading list.'), findsWidgets);

    await _search(tester, '');
    expect(find.byType(SearchResultRow), findsNothing);
    expect(find.byType(TreeRowTile), findsWidgets);
  });

  testWidgets('it waits for typing to stop, and keeps the last results meanwhile', (tester) async {
    final backend = FakeBackend();
    await pumpShell(tester, backend: backend);
    await _search(tester, 'journal');
    expect(find.text('Journal'), findsWidgets);

    await tester.enterText(_box, 'journ');
    await tester.pump(const Duration(milliseconds: 50));
    await tester.enterText(_box, 'jour');
    await tester.pump(const Duration(milliseconds: 50));
    // Still the last results, not a blank list.
    expect(find.byType(SearchResultRow), findsOneWidget);
    await tester.pump(searchDelay);
    await tester.pumpAndSettle();

    expect(backend.searches, ['journal', 'jour']);
  });

  testWidgets('no match and a failed search each say so', (tester) async {
    final backend = FakeBackend();
    await pumpShell(tester, backend: backend);
    await _search(tester, 'zebra');
    expect(find.text('No pages match.'), findsOneWidget);

    backend.searchFails = true;
    await _search(tester, 'journal');
    expect(find.text('Search failed. The server is unreachable.'), findsOneWidget);
  });

  testWidgets('a finished search says how many pages match', (tester) async {
    await pumpShell(tester);
    tester.takeAnnouncements();

    await tester.enterText(_box, 'journal');
    await tester.pump();
    // Nothing while the search waits for typing to stop.
    expect(tester.takeAnnouncements(), isEmpty);
    await tester.pump(searchDelay);
    await tester.pumpAndSettle();
    expect(tester.takeAnnouncements().map((said) => said.message), ['1 page matches']);

    // Every one of the five local pages has "Body of" in its text.
    await _search(tester, 'body');
    expect(tester.takeAnnouncements().map((said) => said.message), ['5 pages match']);

    // A redraw without a new search says nothing again.
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    expect(tester.takeAnnouncements(), isEmpty);

    // No match reads out its own message; no count.
    await _search(tester, 'zebra');
    expect(tester.takeAnnouncements(), isEmpty);
  });

  testWidgets('opening a result redraws the two rows whose mark moved, not the list', (
    tester,
  ) async {
    await pumpShell(tester);
    await _search(tester, 'body');
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();

    final counts = BuildCounts()..start();
    await tester.tap(find.text('Reading list'));
    await tester.pumpAndSettle();
    counts.stop();
    expect(counts.of(SearchResultsList), 0);
    expect(counts.of(SearchResultRow), 0);
  });
}
