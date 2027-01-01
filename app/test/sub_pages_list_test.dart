// An empty page's sub-pages under its line: listed by title with their icons, gone once the
// page has text, read again as they change, and a failed read with Try again (docs/03 §4).
import 'dart:async';
import 'dart:convert';

import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/page_links.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/page/page_links_footer.dart';
import 'package:cortexmd/src/ui/page/sub_pages_list.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/editor_harness.dart';
import 'support/fake_backend.dart';
import 'support/tiptap.dart';

const _refused = BridgeError(code: 'BUSY', message: 'The index is busy.');

// Journal, with no text and sub-pages titled `titles`.
FakeBackend _journal(List<String> titles) {
  final backend = FakeBackend();
  for (final title in titles) {
    backend.pages['local']!['Journal/$title.md'] = title;
  }
  return backend;
}

Finder _inList(Finder matching) =>
    find.descendant(of: find.byType(SubPagesList), matching: matching);

Future<void> _changed(WidgetTester tester, FakeBackend backend, String path) async {
  backend.eventSink.add(AppEvent(name: 'vault-changed', payload: jsonEncode([path])));
  await tester.pump(const Duration(milliseconds: 500));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('an empty page lists its sub-pages in title order, and a row opens one', (
    tester,
  ) async {
    await openPage(tester, doc([p('')]), backend: _journal(['Day 10', 'Day 9']));

    expect(_inList(find.text('Sub-pages')), findsOneWidget);
    expect(_inList(find.text('2')), findsOneWidget);
    expect(
      tester.getTopLeft(_inList(find.text('Day 9'))).dy,
      lessThan(tester.getTopLeft(_inList(find.text('Day 10'))).dy),
    );

    await tester.tap(_inList(find.text('Day 9')));
    await tester.pumpAndSettle();
    expect(find.text('Body of Day 9.'), findsOneWidget);
  });

  testWidgets('a sub-page shows its own icon, or the page icon without one', (tester) async {
    final backend = _journal(['Day 1', 'Day 2'])..properties['Journal/Day 1.md'] = {'icon': '🗼'};
    await openPage(tester, doc([p('')]), backend: backend);

    expect(_inList(find.text('🗼')), findsOneWidget);
    expect(_inList(find.byIcon(AppIcons.page)), findsOneWidget);
  });

  testWidgets('the list stands close under the line, over Linked from', (tester) async {
    final backend = _journal(['Day 1'])
      ..linking['Journal.md'] = [
        const LinkingPage(path: 'Projects.md', title: 'Projects', snippet: 'See [[Journal]].'),
      ];
    await openPage(tester, doc([p('')]), backend: backend);

    final line = tester.getBottomLeft(find.byType(LineRow)).dy;
    final heading = tester.getTopLeft(_inList(find.text('Sub-pages'))).dy;
    expect(heading - line, inInclusiveRange(24, 60));
    expect(heading, lessThan(tester.getTopLeft(find.byType(PageLinksFooter)).dy));
  });

  testWidgets('a page with text lists none and reads none', (tester) async {
    final backend = _journal(['Day 1'])..readFailures['viewRows'] = _refused;
    await openPage(tester, doc([p('Hello')]), backend: backend);

    expect(find.text('Sub-pages'), findsNothing);
    expect(find.textContaining('Couldn’t list the sub-pages.'), findsNothing);
  });

  testWidgets('an empty page without sub-pages shows nothing', (tester) async {
    await openPage(tester, doc([p('')]));
    expect(find.text('Sub-pages'), findsNothing);
  });

  testWidgets('a lone divider is no text line, so it lists none', (tester) async {
    const divider = {'type': 'horizontalRule'};
    await openPage(tester, doc([divider]), backend: _journal(['Day 1']));
    expect(find.text('Sub-pages'), findsNothing);
  });

  testWidgets('a letter typed takes the list away, and deleting it brings it back', (tester) async {
    final (editor, _) = await openPage(tester, doc([p('')]), backend: _journal(['Day 1']));
    await caret(tester, editor, 0, 0);
    expect(find.text('Sub-pages'), findsOneWidget);

    await typeAsPlatform(tester, 'a');
    await tester.pumpAndSettle();
    expect(find.text('Sub-pages'), findsNothing);

    await typeInto(tester, '', 0);
    await tester.pumpAndSettle();
    expect(find.text('Sub-pages'), findsOneWidget);
  });

  testWidgets('a page that can’t be edited lists them too', (tester) async {
    final backend = _journal(['Day 1'])
      ..rights['Journal.md'] = const PageRights(access: EditAccess.read, startsThreads: false);
    await openPage(tester, doc([p('')]), backend: backend);
    expect(_inList(find.text('Day 1')), findsOneWidget);
  });

  testWidgets('a sub-page added elsewhere joins the list', (tester) async {
    final backend = _journal(['Day 1']);
    await openPage(tester, doc([p('')]), backend: backend);

    backend.pages['local']!['Journal/Day 2.md'] = 'Day 2';
    await _changed(tester, backend, 'Projects.md');
    expect(_inList(find.text('Day 2')), findsNothing);

    await _changed(tester, backend, 'Journal/Day 2.md');
    expect(_inList(find.text('Day 2')), findsOneWidget);
  });

  testWidgets('a failed read says why, and Try again reads the list', (tester) async {
    final backend = _journal(['Day 1'])..readFailures['viewRows'] = _refused;
    await openPage(tester, doc([p('')]), backend: backend);
    expect(_inList(find.text('Couldn’t list the sub-pages. The index is busy.')), findsOneWidget);

    backend.readFailures.clear();
    await tester.tap(_inList(find.text('Try again')));
    await tester.pumpAndSettle();
    expect(_inList(find.text('Day 1')), findsOneWidget);
    expect(find.textContaining('Couldn’t list'), findsNothing);
  });

  testWidgets('a later read that fails keeps the pages shown', (tester) async {
    final backend = _journal(['Day 1']);
    await openPage(tester, doc([p('')]), backend: backend);

    backend.readFailures['viewRows'] = _refused;
    await _changed(tester, backend, 'Journal/Day 1.md');
    expect(_inList(find.text('Day 1')), findsOneWidget);
    expect(find.textContaining('Couldn’t list'), findsNothing);
  });

  testWidgets('a page closed while the list is read takes no answer', (tester) async {
    final backend = _journal(['Day 1']);
    final gate = backend.readGates['viewRows'] = Completer<void>();
    await openPage(tester, doc([p('')]), backend: backend);
    await tester.pumpWidget(const SizedBox());

    gate.complete();
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });

  for (final (count, more) in [(50, false), (51, true)]) {
    testWidgets('$count sub-pages ${more ? 'end in' : 'need no'} Show more pages', (tester) async {
      final titles = [for (var day = 1; day <= count; day++) 'Day $day'];
      await openPage(tester, doc([p('')]), backend: _journal(titles));

      expect(_inList(find.text('$count')), findsOneWidget);
      expect(_inList(find.text('Day 50')), findsOneWidget);
      expect(_inList(find.text('Show more pages')), more ? findsOneWidget : findsNothing);
      if (!more) return;

      expect(_inList(find.text('Day 51')), findsNothing);
      await tester.ensureVisible(_inList(find.text('Show more pages')));
      await tester.pumpAndSettle();
      await tester.tap(_inList(find.text('Show more pages')));
      await tester.pumpAndSettle();
      expect(_inList(find.text('Day 51')), findsOneWidget);
      expect(_inList(find.text('Show more pages')), findsNothing);
    });
  }

  testWidgets('at 320 px and 200% text a long title wraps and is not cut off', (tester) async {
    const long = 'Europe and United Kingdom trip, 18 to 29 August 2026';
    await openPage(tester, doc([p('')]), backend: _journal([long]));
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    tester.view.physicalSize = const Size(320, 700);
    await tester.pumpAndSettle();
    final page = find.descendant(of: find.byType(EditorView), matching: find.byType(Scrollable));
    await tester.scrollUntilVisible(_inList(find.text(long)), 100, scrollable: page.first);
    await tester.pumpAndSettle();

    final title = tester.getRect(_inList(find.text(long)));
    expect(title.right, lessThanOrEqualTo(320));
    expect(title.height, greaterThan(60));
    expect(tester.takeException(), isNull);
  });
}
