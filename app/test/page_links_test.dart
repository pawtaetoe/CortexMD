// A page's foot: Linked from, each page with the line that links (docs/03 §4).
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/rust/api/page_links.dart';
import 'package:cortexmd/src/state/page_links.dart';
import 'package:cortexmd/src/ui/page/page_links_footer.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _fromProjects = LinkingPage(
  path: 'Projects.md',
  title: 'Projects',
  snippet: 'See [[Journal]].',
);

Future<void> openJournal(WidgetTester tester, FakeBackend backend) async {
  await pumpShell(tester, backend: backend);
  await tester.tap(find.text('Journal'));
  await tester.pumpAndSettle();
  final lines = find.descendant(of: find.byType(EditorView), matching: find.byType(Scrollable));
  await tester.scrollUntilVisible(find.byType(PageLinksFooter), 200, scrollable: lines.first);
  await tester.pumpAndSettle();
}

Finder inFoot(Finder matching) =>
    find.descendant(of: find.byType(PageLinksFooter), matching: matching);

void main() {
  testWidgets('the foot lists the pages linking here, and a title opens its page', (tester) async {
    await openJournal(tester, FakeBackend()..linking['Journal.md'] = [_fromProjects]);

    expect(inFoot(find.text('Linked from')), findsOneWidget);
    expect(inFoot(find.text('1')), findsOneWidget);
    expect(inFoot(find.text('See [[Journal]].')), findsOneWidget);

    await tester.tap(inFoot(find.text('Projects')));
    await tester.pumpAndSettle();
    expect(find.text('Body of Projects.'), findsOneWidget);
  });

  testWidgets('the list fits a small phone at twice the text size', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    tester.view
      ..physicalSize = const Size(320, 640)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final links = PageLinks(
      backend: FakeBackend()..linking['Journal.md'] = [_fromProjects],
      path: 'Journal.md',
    );
    addTearDown(links.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(child: PageLinksFooter(links: links)),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Linked from'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('with no page linking here, the foot shows nothing', (tester) async {
    await openJournal(tester, FakeBackend());

    expect(find.text('Linked from'), findsNothing);
  });
}
