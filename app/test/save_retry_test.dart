// A failed save says so above the view with Try again, which saves at once.
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/shell_harness.dart';

Finder _row(String title) => find.descendant(of: find.byType(RowBody), matching: find.text(title));

Finder _titleField(String title) =>
    find.byWidgetPredicate((widget) => widget is EditableText && widget.controller.text == title);

const _refused = BridgeError(
  code: 'NOT_WRITABLE',
  message: '“Journal.md” is read-only. Turn off Read-only in its Properties, then try again.',
);

const _notice =
    'Couldn’t save “Journal 2026”. “Journal.md” is read-only. Turn off Read-only in its '
    'Properties, then try again. What you typed is kept while CortexMD stays open.';

Future<void> _retry(WidgetTester tester) async {
  await tester.tap(find.text('Try again'));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a failed save offers Try again, which saves at once', (tester) async {
    final semantics = tester.ensureSemantics();
    final backend = await pumpShell(tester);
    await tester.tap(_row('Journal'));
    await tester.pumpAndSettle();
    backend.saveFailures.add(_refused);

    await tester.enterText(_titleField('Journal'), 'Journal 2026');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(find.text(_notice), findsOneWidget);
    // The page is in sight already.
    expect(find.text('Open the page'), findsNothing);
    expect(backend.saved, isEmpty);

    final counts = BuildCounts()..start();
    await _retry(tester);
    expect(backend.savedFrontmatter.single, contains('Journal 2026'));
    expect(find.text('Saved'), findsOneWidget);
    expect(find.text('Try again'), findsNothing);
    // The line's and the notice's own builders redraw, not the line, the editor or its text.
    expect(counts.of(SaveLine), 0);
    expect(counts.of(EditorView), 0);
    expect(counts.of(EditableText), 0);
    semantics.dispose();
  });

  testWidgets('Try again that fails again keeps the edits and says so', (tester) async {
    final semantics = tester.ensureSemantics();
    final backend = await pumpShell(tester);
    await tester.tap(_row('Journal'));
    await tester.pumpAndSettle();
    backend.saveFailures.addAll([_refused, _refused]);

    await tester.enterText(_titleField('Journal'), 'Journal 2026');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    await _retry(tester);
    expect(find.text(_notice), findsOneWidget);
    expect(find.text('Try again'), findsOneWidget);
    expect(backend.saved, isEmpty);

    await _retry(tester);
    expect(backend.savedFrontmatter.single, contains('Journal 2026'));
    semantics.dispose();
  });
}
