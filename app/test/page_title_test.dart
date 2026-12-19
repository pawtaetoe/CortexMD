// The page title is one line: pasted line breaks become spaces.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Finder _row(String title) => find.descendant(of: find.byType(RowBody), matching: find.text(title));

Finder _titleField() => find.byWidgetPredicate(
  (widget) => widget is EditableText && widget.focusNode.debugLabel == 'title',
);

EditableText _title(WidgetTester tester) => tester.widget<EditableText>(_titleField());

// Puts text in Journal's title and waits for the save.
Future<FakeBackend> _typeTitle(WidgetTester tester, String text) async {
  final backend = await pumpShell(tester);
  await tester.tap(_row('Journal'));
  await tester.pumpAndSettle();
  await tester.enterText(_titleField(), text);
  await tester.pump(const Duration(seconds: 1));
  await tester.pumpAndSettle();
  return backend;
}

void main() {
  testWidgets('a pasted two-line title is saved as one line', (tester) async {
    final backend = await _typeTitle(tester, 'a\nb');
    expect(_title(tester).controller.text, 'a b');
    expect(_title(tester).controller.selection, const TextSelection.collapsed(offset: 3));
    expect(backend.savedFrontmatter.last, contains('"title":"a b"'));
  });

  testWidgets('blank lines and spaces around a break become one space', (tester) async {
    await _typeTitle(tester, 'Plan  \r\n\r\n  for 2026\rnow');
    expect(_title(tester).controller.text, 'Plan for 2026 now');
  });

  testWidgets('line breaks at either end are dropped', (tester) async {
    await _typeTitle(tester, '\n Journal 2026 \n');
    expect(_title(tester).controller.text, 'Journal 2026');
  });

  testWidgets('a title with no break keeps its spaces', (tester) async {
    await _typeTitle(tester, ' Journal  2026 ');
    expect(_title(tester).controller.text, ' Journal  2026 ');
  });
}
