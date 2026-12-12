// A failed save says so with Retry, which saves at once (the React app's SaveStatus).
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

// Presses Retry as a screen reader does. Tests run as Android, a touch screen, where the
// page tools' 48 px hit area lies over the save line; Phase 3 moves the line clear of it.
Future<void> _retry(WidgetTester tester) async {
  tester.semantics.tap(find.semantics.byLabel('Retry'));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a failed save offers Retry, which saves at once', (tester) async {
    final semantics = tester.ensureSemantics();
    final backend = await pumpShell(tester);
    await tester.tap(_row('Journal'));
    await tester.pumpAndSettle();
    backend.saveFailures.add(_refused);

    await tester.enterText(_titleField('Journal'), 'Journal 2026');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(find.textContaining('Couldn’t save. “Journal.md” is read-only.'), findsOneWidget);
    expect(backend.saved, isEmpty);

    final counts = BuildCounts()..start();
    await _retry(tester);
    expect(backend.savedFrontmatter.single, contains('Journal 2026'));
    expect(find.text('Saved'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
    // The line's own builder redraws, not the line, the editor or its text.
    expect(counts.of(SaveLine), 0);
    expect(counts.of(EditorView), 0);
    expect(counts.of(EditableText), 0);
    semantics.dispose();
  });

  testWidgets('Retry that fails again keeps the edits and says so', (tester) async {
    final semantics = tester.ensureSemantics();
    final backend = await pumpShell(tester);
    await tester.tap(_row('Journal'));
    await tester.pumpAndSettle();
    backend.saveFailures.addAll([_refused, _refused]);

    await tester.enterText(_titleField('Journal'), 'Journal 2026');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    await _retry(tester);
    expect(find.text('Retry'), findsOneWidget);
    expect(backend.saved, isEmpty);

    await _retry(tester);
    expect(backend.savedFrontmatter.single, contains('Journal 2026'));
    semantics.dispose();
  });
}
