// The open agent threads on a sidebar row: the agent's mark with the count beside it.
import 'dart:convert';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/rust/api/tree.dart';
import 'package:cortexmd/src/ui/kit/hands.dart';
import 'package:cortexmd/src/ui/sidebar/agent_count.dart';
import 'package:cortexmd/src/ui/sidebar/pinned_section.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/editor_harness.dart';
import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _long = 'Quarterly planning, infrastructure migration checklist and rollback notes';

// Lists each page with the agent threads `open` gives it.
class _Backend extends FakeBackend {
  final open = <String, int>{};

  @override
  Future<List<SideTree>> pageTrees() async => [
    for (final side in await super.pageTrees())
      SideTree(
        id: side.id,
        kind: side.kind,
        name: side.name,
        badge: side.badge,
        archived: side.archived,
        writable: side.writable,
        rows: [
          for (final row in side.rows)
            TreeRow(
              key: row.key,
              path: row.path,
              title: row.title,
              icon: row.icon,
              depth: row.depth,
              descendants: row.descendants,
              agentThreads: open[row.path] ?? 0,
              conflict: row.conflict,
            ),
        ],
      ),
  ];
}

Finder _row(String title) => find.ancestor(of: find.text(title), matching: find.byType(RowBody));

Finder _in(Finder row, Finder matching) => find.descendant(of: row, matching: matching);

void main() {
  testWidgets('a row shows the mark with the count beside it, and nothing at zero', (tester) async {
    final semantics = tester.ensureSemantics();
    await pumpShell(tester, backend: _Backend()..open[editorPage] = 2);

    final row = _row('Journal');
    final mark = _in(row, find.byType(AgentMark));
    final count = _in(row, find.text('2'));
    expect(tester.getRect(mark).right, lessThan(tester.getRect(count).left));
    expect(find.byType(AgentMark), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp('2 open agent notes')), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp('0 open')), findsNothing);
    semantics.dispose();
  });

  testWidgets('a long name is cut short of the count at 200% text', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final backend = _Backend()
      ..pages['local']!['Long.md'] = _long
      ..open['Long.md'] = 12;
    await pumpShell(tester, backend: backend);

    final row = _row(_long);
    final count = tester.getRect(_in(row, find.byType(AgentCount)));
    expect(tester.takeException(), isNull);
    expect(tester.getRect(_in(row, find.text(_long))).right, lessThanOrEqualTo(count.left));
    expect(count.right, lessThanOrEqualTo(tester.getRect(row).right));
  });

  testWidgets('a pinned row counts too', (tester) async {
    await pumpShell(tester, backend: _Backend()..open[editorPage] = 1);
    shellWorkspace(tester).pins.toggle(editorPage);
    await tester.pumpAndSettle();

    expect(_in(find.byType(PinnedBody), find.text('1')), findsOneWidget);
  });

  testWidgets('the count follows a change made elsewhere, as by sync', (tester) async {
    final backend = _Backend();
    await pumpShell(tester, backend: backend);
    expect(find.byType(AgentMark), findsNothing);

    backend.open[editorPage] = 1;
    backend.eventSink.add(const AppEvent(name: 'vault-changed', payload: '[]'));
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();

    expect(_in(_row('Journal'), find.text('1')), findsOneWidget);
  });

  testWidgets('accepting a change on the open page takes it off the row', (tester) async {
    final backend = _Backend()
      ..open[editorPage] = 1
      ..reviews[editorPage] = 'review'
      ..threads['review'] = [
        const ReviewThread(
          id: 'c1',
          title: '“Text”',
          change: ProposedChange(old: 'Text', new_: 'Words'),
          comments: [ThreadComment(id: 'm1', writer: 'Agent', text: 'Plainer.')],
          onPage: false,
        ),
      ];
    final body = jsonDecode(docJson(['Text'])) as Map<String, Object?>;
    final (editor, _) = await openPage(tester, body, backend: backend);
    editor.review!.show();
    await tester.pumpAndSettle();
    final counted = _in(find.byType(RowBody), find.byType(AgentMark));
    expect(counted, findsOneWidget);

    // As app-core leaves the page and its index.
    backend
      ..open.clear()
      ..reviews[editorPage] = '';
    await tester.tap(find.text('Accept change'));
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();

    expect(backend.threadOps, ['accept $editorPage c1']);
    expect(counted, findsNothing);
  });
}
