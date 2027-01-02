// Android's Back on a page whose new last line was tapped and then deleted again, or left empty:
// the keyboard goes, and the page still shows all of its lines.
import 'dart:convert';

import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

Map<String, Object?> _table() => node('table', [
  for (var row = 0; row < 3; row++)
    node('tableRow', [
      for (var column = 0; column < 3; column++)
        node(row == 0 ? 'tableHeader' : 'tableCell', [p('')]),
    ]),
]);

Future<void> _keyboard(WidgetTester tester, double height) async {
  for (final share in const [0.3, 0.7, 1.0]) {
    final from = tester.view.viewInsets.bottom;
    tester.view.viewInsets = FakeViewPadding(bottom: from + (height - from) * share);
    await tester.pump(const Duration(milliseconds: 40));
  }
  await tester.pumpAndSettle();
}

void main() {
  for (final deletes in [0, 1, 2]) {
    for (final (name, body, subPages) in [
      ('a table', [_table()], <String>[]),
      ('a table over sub-pages', [_table()], ['Day 1', 'Day 2']),
      ('text', [p('first')], <String>[]),
      ('a table over an empty line', [_table(), p('')], <String>[]),
    ]) {
      testWidgets('Back after tapping below $name and $deletes deletes keeps the page whole', (
        tester,
      ) async {
        debugDefaultTargetPlatformOverride = TargetPlatform.android;
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.reset);
        try {
          final backend = FakeBackend()..bodies[editorPage] = jsonEncode(doc(body));
          for (final title in subPages) {
            backend.pages['local']!['Journal/$title.md'] = title;
          }
          await pumpShell(tester, backend: backend, size: const Size(390, 844));
          final workspace = shellWorkspace(tester);
          await workspace.openPage(editorPage, 'Journal');
          await tester.pumpAndSettle();

          final page = tester.getRect(find.byType(EditorView));
          await tester.tapAt(Offset(page.center.dx, page.bottom - 20));
          await tester.pump();
          expect(tester.takeException(), isNull, reason: 'tapped');
          await _keyboard(tester, 340);
          expect(tester.takeException(), isNull, reason: 'keyboard up');
          for (var press = 0; press < deletes; press++) {
            await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
            await tester.pumpAndSettle();
            expect(tester.takeException(), isNull, reason: 'deleted');
          }
          await _keyboard(tester, 0);
          expect(tester.takeException(), isNull, reason: 'keyboard down');
          expect(find.byType(ErrorWidget), findsNothing);
          await tester.pump(const Duration(seconds: 3));
          await tester.pumpAndSettle();
          expect(tester.takeException(), isNull, reason: 'saved');

          await tester.binding.handlePopRoute();
          await tester.pumpAndSettle();
          expect(tester.takeException(), isNull, reason: 'left the page');
          await workspace.openPage(editorPage, 'Journal');
          await tester.pumpAndSettle();
          expect(tester.takeException(), isNull, reason: 'came back');
          expect(find.byType(ErrorWidget), findsNothing);
          expect(find.byType(LineRow), findsWidgets);
        } finally {
          debugDefaultTargetPlatformOverride = null;
        }
      });
    }
  }
}
