// Breadcrumbs (docs/03 §4, Page Header; the React app's Breadcrumbs): the trail a page's
// path gives, the header bar showing it, folding a long trail, the lists beside each crumb,
// a phone's parent in its top bar, and what a change rebuilds.
import 'package:cortexmd/src/rust/api/tree.dart';
import 'package:cortexmd/src/state/breadcrumbs.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/layout.dart';
import 'package:cortexmd/src/ui/page/breadcrumbs.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

final _local = tree('local', SideKind.local, 'This device', rowsOf(localPages, ''));

Finder _trail() => find.byType(BreadcrumbTrail);

Finder _inTrail(String text) => find.descendant(of: _trail(), matching: find.text(text));

Finder _row(String title) => find.descendant(of: find.byType(Sidebar), matching: find.text(title));

Future<void> _open(WidgetTester tester, String title) async {
  await tester.tap(_row(title));
  await tester.pumpAndSettle();
}

// The labels the open menu lists, and which is checked.
List<(String, bool)> _menu(WidgetTester tester) {
  final menu = find.bySemanticsLabel('Menu').last;
  return [
    for (final element in find.descendant(of: menu, matching: find.byType(Text)).evaluate())
      (
        (element.widget as Text).data!,
        find
            .descendant(
              of: find
                  .ancestor(of: find.byWidget(element.widget), matching: find.byType(Row))
                  .first,
              matching: find.byIcon(AppIcons.chosen),
            )
            .evaluate()
            .isNotEmpty,
      ),
  ];
}

// Pages a/b/c/d/e, each inside the one before, on Local.
FakeBackend _deep() {
  final backend = FakeBackend();
  backend.pages['local']!.addAll({
    'Garden.md': 'Garden',
    'Garden/Beds.md': 'Beds',
    'Garden/Beds/North.md': 'North',
    'Garden/Beds/North/Roses.md': 'Roses',
    'Garden/Beds/North/Roses/Pruning.md': 'Pruning',
  });
  return backend;
}

void main() {
  group('the trail', () {
    test('a top-level page has none while one side shows', () {
      expect(trailOf(_local, 'Journal.md'), isEmpty);
    });

    test('a top-level page starts at its side while two or more show', () {
      final trail = trailOf(_local, 'Journal.md', sideName: 'This device');
      expect(trail.map((crumb) => crumb.title), ['This device', 'Journal']);
      final side = trail.first;
      expect(side.path, isNull);
      expect(side.beside.map((page) => page.title), ['Journal', 'Projects', 'Reading list']);
      expect(side.checked, 'Journal.md');
      expect(trail.last.current, isTrue);
    });

    test('a page inside another lists its holder, then itself', () {
      final trail = trailOf(_local, 'Projects/Native app.md');
      expect(trail, hasLength(2));
      final (holder, page) = (trail[0], trail[1]);
      expect((holder.title, holder.path, holder.current), ('Projects', 'Projects.md', false));
      // The pages next to Projects, its own marked.
      expect(holder.beside.map((page) => page.title), ['Journal', 'Projects', 'Reading list']);
      expect(holder.checked, 'Projects.md');
      expect(
        (page.title, page.current, page.checked),
        ('Native app', true, 'Projects/Native app.md'),
      );
      expect(page.beside.map((page) => page.title), ['Editor spike', 'Native app']);
    });

    test('a folder with no page of its own lists the pages in it, opening nothing', () {
      final folders = tree('local', SideKind.local, 'This device', [
        const TreeRow(key: 'Notes', title: 'Notes', depth: 0, descendants: 2),
        row('Notes/Idea.md', 'Idea', depth: 1),
        row('Notes/Plan.md', 'Plan', depth: 1),
      ]);
      final trail = trailOf(folders, 'Notes/Plan.md');
      expect(trail.first.path, isNull);
      expect(trail.first.beside.map((page) => page.title), ['Idea', 'Plan']);
      expect(trail.first.checked, 'Notes/Plan.md');
    });

    test('a page the tree doesn\'t list has none', () {
      expect(trailOf(_local, 'Gone.md', sideName: 'This device'), isEmpty);
    });
  });

  group('the header bar', () {
    testWidgets('a top-level page shows no trail with one side', (tester) async {
      await pumpShell(tester);
      await _open(tester, 'Journal');
      expect(_trail(), findsNothing);
    });

    testWidgets('a crumb opens its page; the page itself is not a link', (tester) async {
      await pumpShell(tester);
      await tester.tap(find.bySemanticsLabel('Unfold Projects'));
      await tester.pumpAndSettle();
      await _open(tester, 'Native app');

      expect(_inTrail('Native app'), findsOneWidget);
      expect(find.bySemanticsLabel('Native app, this page'), findsOneWidget);
      await tester.tap(_inTrail('Projects'));
      await tester.pumpAndSettle();
      expect(find.text('Body of Projects.'), findsOneWidget);
    });

    testWidgets('the chevron lists the pages beside a crumb, its own checked', (tester) async {
      await pumpShell(tester);
      await tester.tap(find.bySemanticsLabel('Unfold Projects'));
      await tester.pumpAndSettle();
      await _open(tester, 'Native app');

      await tester.tap(find.bySemanticsLabel('Show pages next to Native app'));
      await tester.pumpAndSettle();
      expect(_menu(tester), [('Editor spike', false), ('Native app', true)]);
      await tester.tap(find.text('Editor spike').last);
      await tester.pumpAndSettle();
      expect(find.text('Body of Editor spike.'), findsOneWidget);
    });

    testWidgets('with two sides a page starts at its side, which lists its pages', (tester) async {
      await pumpShell(tester, backend: FakeBackend(paired: true));
      await _open(tester, 'Roadmap');

      expect(_inTrail('Synced'), findsOneWidget);
      await tester.tap(find.bySemanticsLabel('Show pages in Synced'));
      await tester.pumpAndSettle();
      expect(_menu(tester), [('Roadmap', true), ('Team notes', false)]);
    });

    testWidgets('a long trail keeps the first and last two, folding the rest into …', (
      tester,
    ) async {
      final backend = _deep();
      await pumpShell(tester, backend: backend);
      await shellWorkspace(tester).openPage('Garden/Beds/North/Roses/Pruning.md', 'Pruning');
      await tester.pumpAndSettle();

      expect(_inTrail('Garden'), findsOneWidget);
      expect(_inTrail('Beds'), findsNothing);
      expect(_inTrail('Roses'), findsOneWidget);
      expect(_inTrail('Pruning'), findsOneWidget);
      await tester.tap(find.bySemanticsLabel('Show Beds / North'));
      await tester.pumpAndSettle();
      expect(_menu(tester), [('Beds', false), ('North', false)]);
      await tester.tap(find.text('North').last);
      await tester.pumpAndSettle();
      expect(find.text('Body of North.'), findsOneWidget);
    });

    testWidgets('a page renamed elsewhere renames its crumb', (tester) async {
      final backend = await pumpShell(tester);
      await tester.tap(find.bySemanticsLabel('Unfold Projects'));
      await tester.pumpAndSettle();
      await _open(tester, 'Native app');

      backend.pages['local']!['Projects.md'] = 'Work';
      await shellWorkspace(tester).refreshTrees();
      await tester.pumpAndSettle();
      expect(_inTrail('Work'), findsOneWidget);
    });
  });

  group('render scope', () {
    testWidgets('trees read again unchanged rebuild no trail, row or page', (tester) async {
      await pumpShell(tester);
      await tester.tap(find.bySemanticsLabel('Unfold Projects'));
      await tester.pumpAndSettle();
      await _open(tester, 'Native app');

      final counts = BuildCounts()..start();
      await shellWorkspace(tester).refreshTrees();
      await tester.pumpAndSettle();
      counts.stop();

      expect(counts.of(BreadcrumbTrail), 0);
      expect(counts.of(PageBody), 0);
      expect(counts.of(MainArea), 0);
      expect(counts.of(TabFace), 0);
    });

    testWidgets('opening a page from a crumb builds the new trail, not the sidebar', (
      tester,
    ) async {
      await pumpShell(tester);
      await tester.tap(find.bySemanticsLabel('Unfold Projects'));
      await tester.pumpAndSettle();
      await _open(tester, 'Native app');

      final counts = BuildCounts()..start();
      await tester.tap(_inTrail('Projects'));
      await tester.pumpAndSettle();
      counts.stop();

      expect(counts.of(Sidebar), 0);
      expect(counts.of(SideSection), 0);
      // Only the two rows whose mark moved.
      expect(counts.of(RowBody), 2);
      expect(counts.of(TabStrip), 0);
    });
  });

  group('on a phone', () {
    testWidgets('the top bar shows the parent, which opens it', (tester) async {
      await pumpShell(tester, size: const Size(390, 844));
      await shellWorkspace(tester).openPage('Projects/Native app.md', 'Native app');
      await tester.pumpAndSettle();

      expect(_trail(), findsNothing);
      final parent = find.descendant(of: find.byType(ParentCrumb), matching: find.text('Projects'));
      expect(parent, findsOneWidget);
      expect(
        tester
            .getSize(find.ancestor(of: parent, matching: find.byType(GestureDetector)).first)
            .height,
        // Tests run as Android, whose target is the larger one.
        greaterThanOrEqualTo(touchTarget),
      );
      await tester.tap(parent);
      await tester.pumpAndSettle();
      expect(find.text('Body of Projects.'), findsOneWidget);
      expect(tester.takeException(), isNull);
    });

    testWidgets('a top-level page shows only its title', (tester) async {
      await pumpShell(tester, size: const Size(390, 844));
      await shellWorkspace(tester).openPage('Journal.md', 'Journal');
      await tester.pumpAndSettle();
      expect(
        find.descendant(of: find.byType(ParentCrumb), matching: find.byType(Text)),
        findsNothing,
      );
    });
  });
}
