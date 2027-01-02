// A page's sub-pages as rows of it: where a line holds only a link to one, and after the text
// for those it doesn't link, by title. Read again as they change, and a failed read with Try
// again (docs/03 §4).
import 'dart:async';
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/page_row.dart';
import 'package:cortexmd/src/ui/page/sub_pages_list.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/editor_harness.dart';
import 'support/fake_backend.dart';
import 'support/tiptap.dart';

const _refused = BridgeError(code: 'BUSY', message: 'The index is busy.');

// Journal with sub-pages titled `titles`.
FakeBackend _journal(List<String> titles) {
  final backend = FakeBackend();
  for (final title in titles) {
    backend.pages['local']!['Journal/$title.md'] = title;
  }
  return backend;
}

Map<String, Object?> _link(String target, [String? alias]) => {
  'type': 'wikilink',
  'attrs': {'target': target, 'alias': alias},
};

Map<String, Object?> _linkLine(String target, [String? alias]) =>
    node('paragraph', [_link(target, alias)]);

// Rows after the text, and rows standing in its lines.
Finder _after(Finder matching) =>
    find.descendant(of: find.byType(SubPagesList), matching: matching);

Finder _inLines(Finder matching) => find.descendant(of: find.byType(LineRow), matching: matching);

List<String> _titles(WidgetTester tester, Finder rows) => [
  for (final row in tester.widgetList<PageRow>(rows)) row.title,
];

Future<void> _changed(WidgetTester tester, FakeBackend backend, String path) async {
  backend.eventSink.add(AppEvent(name: 'vault-changed', payload: jsonEncode([path])));
  await tester.pump(const Duration(milliseconds: 500));
  await tester.pumpAndSettle();
}

void main() {
  group('after the text', () {
    for (final (kind, body) in [('blank', p('')), ('written', p('Hello'))]) {
      testWidgets('a $kind page lists its sub-pages by title, and a row opens one', (tester) async {
        await openPage(tester, doc([body]), backend: _journal(['Day 10', 'Day 9']));
        expect(_titles(tester, _after(find.byType(PageRow))), ['Day 9', 'Day 10']);
        expect(find.text('Sub-pages'), findsNothing);

        await tester.tap(_after(find.text('Day 9')));
        await tester.pumpAndSettle();
        expect(find.text('Body of Day 9.'), findsOneWidget);
      });
    }

    testWidgets('a page without sub-pages lists none', (tester) async {
      await openPage(tester, doc([p('')]));
      expect(find.byType(PageRow), findsNothing);
    });

    testWidgets('one linked inside a sentence is not listed again', (tester) async {
      final sentence = node('paragraph', [text('See '), _link('Journal/Day 1')]);
      await openPage(tester, doc([sentence]), backend: _journal(['Day 1', 'Day 2']));
      expect(_titles(tester, find.byType(PageRow)), ['Day 2']);
    });

    testWidgets('a page that can’t be edited lists them too', (tester) async {
      final backend = _journal(['Day 1'])
        ..rights['Journal.md'] = const PageRights(access: EditAccess.read, startsThreads: false);
      await openPage(tester, doc([p('')]), backend: backend);
      expect(_after(find.text('Day 1')), findsOneWidget);
    });

    testWidgets('a sub-page added elsewhere joins them', (tester) async {
      final backend = _journal(['Day 1']);
      await openPage(tester, doc([p('')]), backend: backend);

      backend.pages['local']!['Journal/Day 2.md'] = 'Day 2';
      await _changed(tester, backend, 'Projects.md');
      expect(_after(find.text('Day 2')), findsNothing);

      await _changed(tester, backend, 'Journal/Day 2.md');
      expect(_after(find.text('Day 2')), findsOneWidget);
    });

    testWidgets('a failed read says why, and Try again reads them', (tester) async {
      final backend = _journal(['Day 1'])..readFailures['viewRows'] = _refused;
      await openPage(tester, doc([p('')]), backend: backend);
      expect(_after(find.text('Couldn’t list the sub-pages. The index is busy.')), findsOneWidget);

      backend.readFailures.clear();
      await tester.tap(_after(find.text('Try again')));
      await tester.pumpAndSettle();
      expect(_after(find.text('Day 1')), findsOneWidget);
      expect(find.textContaining('Couldn’t list'), findsNothing);
    });

    testWidgets('a later read that fails keeps the rows shown', (tester) async {
      final backend = _journal(['Day 1']);
      await openPage(tester, doc([p('')]), backend: backend);

      backend.readFailures['viewRows'] = _refused;
      await _changed(tester, backend, 'Journal/Day 1.md');
      expect(_after(find.text('Day 1')), findsOneWidget);
      expect(find.textContaining('Couldn’t list'), findsNothing);
    });

    testWidgets('a page closed while they are read takes no answer', (tester) async {
      final backend = _journal(['Day 1']);
      final gate = backend.readGates['viewRows'] = Completer<void>();
      await openPage(tester, doc([p('')]), backend: backend);
      await tester.pumpWidget(const SizedBox());

      gate.complete();
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    });

    for (final (count, more) in [(50, false), (51, true)]) {
      testWidgets('$count sub-pages ${more ? 'end in' : 'need no'} Show more pages', (
        tester,
      ) async {
        final titles = [for (var day = 1; day <= count; day++) 'Day $day'];
        await openPage(tester, doc([p('')]), backend: _journal(titles));

        expect(_after(find.byType(PageRow)), findsNWidgets(50));
        expect(_after(find.text('Show more pages')), more ? findsOneWidget : findsNothing);
        if (!more) return;

        await tester.ensureVisible(_after(find.text('Show more pages')));
        await tester.pumpAndSettle();
        await tester.tap(_after(find.text('Show more pages')));
        await tester.pumpAndSettle();
        expect(_after(find.text('Day 51')), findsOneWidget);
        expect(_after(find.text('Show more pages')), findsNothing);
      });
    }
  });

  group('in a line', () {
    testWidgets('links alone on their lines are rows in the page’s order', (tester) async {
      await openPage(
        tester,
        doc([_linkLine('Journal/Web', 'Web'), p('Between'), _linkLine('Journal/Crypto', 'Crypto')]),
        backend: _journal(['Crypto', 'Misc', 'Web']),
      );
      expect(_titles(tester, _inLines(find.byType(PageRow))), ['Web', 'Crypto']);
      expect(_titles(tester, _after(find.byType(PageRow))), ['Misc']);

      await tester.tap(_inLines(find.text('Web')));
      await tester.pumpAndSettle();
      expect(find.text('Body of Web.'), findsOneWidget);
    });

    testWidgets('a row shows the sub-page’s title as it is now, and its icon', (tester) async {
      final backend = _journal(['Day 1', 'Day 2'])..properties['Journal/Day 1.md'] = {'icon': '🗼'};
      await openPage(
        tester,
        doc([_linkLine('Journal/Day 1', 'Old name'), _linkLine('journal/day 2')]),
        backend: backend,
      );
      expect(_titles(tester, _inLines(find.byType(PageRow))), ['Day 1', 'Day 2']);
      expect(_inLines(find.text('🗼')), findsOneWidget);
      expect(_inLines(find.byIcon(AppIcons.page)), findsOneWidget);

      backend.pages['local']!['Journal/Day 2.md'] = 'Renamed';
      await _changed(tester, backend, 'Journal/Day 2.md');
      expect(_inLines(find.text('Renamed')), findsOneWidget);
    });

    testWidgets('other links stay links', (tester) async {
      await openPage(
        tester,
        doc([
          _linkLine('Projects'),
          _linkLine('Journal/Day 1/Deeper'),
          _linkLine('Journal/Gone', 'Gone'),
          bullets([
            [_linkLine('Journal/Day 1')],
          ]),
        ]),
        backend: _journal(['Day 1']),
      );
      expect(find.byType(PageRow), findsNothing);
      expect(_inLines(find.text('Gone')), findsOneWidget);
    });

    testWidgets('words typed beside a link make it a link again, and taken out a row', (
      tester,
    ) async {
      final (editor, _) = await openPage(
        tester,
        doc([_linkLine('Journal/Day 1')]),
        backend: _journal(['Day 1']),
      );
      await caret(tester, editor, 0, 1);
      await typeAsPlatform(tester, 'a');
      await tester.pumpAndSettle();
      expect(find.byType(PageRow), findsNothing);

      editor.undo();
      await tester.pumpAndSettle();
      expect(_inLines(find.byType(PageRow)), findsOneWidget);
    });

    testWidgets('a link line deleted puts its sub-page after the text', (tester) async {
      final (editor, _) = await openPage(
        tester,
        doc([p('Hello'), _linkLine('Journal/Day 1')]),
        backend: _journal(['Day 1']),
      );
      expect(_after(find.byType(PageRow)), findsNothing);

      editor.selectBlock(editor.idAt(1));
      editor.deleteBlocks();
      await tester.pumpAndSettle();
      expect(_titles(tester, _after(find.byType(PageRow))), ['Day 1']);
    });
  });

  testWidgets('rows in a line and after the text line up', (tester) async {
    await openPage(
      tester,
      doc([_linkLine('Journal/Day 1'), _linkLine('Journal/Day 2')]),
      backend: _journal(['Day 1', 'Day 2', 'Day 3', 'Day 4']),
    );
    final rows = [
      for (final row in find.byType(PageRow).evaluate())
        tester.getRect(find.byElementPredicate((element) => identical(element, row))),
    ];
    expect(rows, hasLength(4));
    for (var at = 1; at < rows.length; at++) {
      expect(rows[at].left, moreOrLessEquals(rows[0].left, epsilon: 1));
      expect(rows[at].height, moreOrLessEquals(rows[0].height, epsilon: 1));
      expect(rows[at].top - rows[at - 1].bottom, moreOrLessEquals(12, epsilon: 3));
    }
  });

  testWidgets('at 320 px and 200% text long titles wrap and are not cut off', (tester) async {
    const long = 'Europe and United Kingdom trip, 18 to 29 August 2026';
    const other = 'Osaka, Kyoto and Kobe trip, 15 to 24 December 2026';
    await openPage(tester, doc([_linkLine('Journal/$long')]), backend: _journal([long, other]));
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    tester.view.physicalSize = const Size(320, 700);
    await tester.pumpAndSettle();
    final page = find.descendant(of: find.byType(EditorView), matching: find.byType(Scrollable));
    for (final title in [_inLines(find.text(long)), _after(find.text(other))]) {
      await tester.scrollUntilVisible(title, 100, scrollable: page.first);
      await tester.pumpAndSettle();
      final shown = tester.getRect(title);
      expect(shown.right, lessThanOrEqualTo(320));
      expect(shown.height, greaterThan(60));
      // The line grows with its row, so nothing after it is covered.
      if (title.evaluate().isNotEmpty && _inLines(title).evaluate().isNotEmpty) {
        expect(
          tester.getRect(find.byType(LineRow).first).bottom,
          // Rounding aside.
          greaterThanOrEqualTo(shown.bottom - 0.01),
        );
      }
    }
    expect(tester.takeException(), isNull);
  });
}
