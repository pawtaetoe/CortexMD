// What the pointer says before a click: the text cursor where a click starts typing, and a fill
// that shows on whatever a button lies on.
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/rust/api/page_links.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/editor_harness.dart';
import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/tiptap.dart';

Future<TestGesture> _mouse(WidgetTester tester) async {
  final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
  await mouse.addPointer(location: Offset.zero);
  addTearDown(mouse.removePointer);
  return mouse;
}

Future<MouseCursor?> _cursorAt(WidgetTester tester, TestGesture mouse, Offset at) async {
  await mouse.moveTo(at);
  await tester.pumpAndSettle();
  return RendererBinding.instance.mouseTracker.debugDeviceActiveCursor(1);
}

Offset _underText(WidgetTester tester) =>
    tester.getRect(find.byType(LineRow).last).bottomCenter + const Offset(0, 60);

Offset _pageFoot(WidgetTester tester) =>
    tester.getRect(find.byType(EditorView)).bottomCenter - const Offset(0, 20);

Finder _button(String label) =>
    find.byWidgetPredicate((widget) => widget is Pressable && widget.label == label);

Color? _fill(WidgetTester tester, Finder button) {
  final box = find.descendant(of: button, matching: find.byType(DecoratedBox)).first;
  return (tester.widget<DecoratedBox>(box).decoration as BoxDecoration).color;
}

Map<String, Object?> _table() => node('table', [
  node('tableRow', [
    for (final words in ['A', 'B']) node('tableCell', [p(words)]),
  ]),
]);

Future<void> _showProjectsAs(WidgetTester tester, String view) async {
  await pumpShell(
    tester,
    backend: FakeBackend()
      ..properties['Projects/Native app.md'] = {'status': 'active', 'priority': 2},
  );
  await tester.tap(find.text('Projects'));
  await tester.pumpAndSettle();
  await tester.tap(find.bySemanticsLabel('Page menu'));
  await tester.pumpAndSettle();
  await tester.tap(find.bySemanticsLabel('Show as $view'));
  await tester.pumpAndSettle();
  await tester.sendKeyEvent(LogicalKeyboardKey.escape);
  await tester.pumpAndSettle();
}

void main() {
  group('under a page’s text', () {
    testDesktop('the text cursor shows, down to the foot of the window', (tester) async {
      await openPage(tester, doc([p('first')]));
      final mouse = await _mouse(tester);
      expect(await _cursorAt(tester, mouse, _underText(tester)), SystemMouseCursors.text);
      expect(await _cursorAt(tester, mouse, _pageFoot(tester)), SystemMouseCursors.text);
    });

    testDesktop('beside the title, where a click does nothing, the arrow stays', (tester) async {
      await openPage(tester, doc([p('first')]));
      final mouse = await _mouse(tester);
      final beside = tester.getTopRight(find.byType(EditorView)) + const Offset(-10, 90);
      expect(await _cursorAt(tester, mouse, beside), SystemMouseCursors.basic);
    });

    testDesktop('a page in Linked from keeps its hand, and the room under it types', (
      tester,
    ) async {
      final backend = FakeBackend()
        ..linking['Journal.md'] = [
          const LinkingPage(path: 'Projects.md', title: 'Projects', snippet: 'See [[Journal]].'),
        ];
      await openPage(tester, doc([p('first')]), backend: backend);
      final mouse = await _mouse(tester);
      final linking = tester.getCenter(find.text('Projects').last);
      expect(await _cursorAt(tester, mouse, linking), SystemMouseCursors.click);
      expect(await _cursorAt(tester, mouse, _pageFoot(tester)), SystemMouseCursors.text);
    });

    testDesktop('a page that can’t be edited keeps the arrow', (tester) async {
      await openPage(tester, doc([p('first')]), backend: FakeBackend()..readOnly = true);
      final mouse = await _mouse(tester);
      expect(await _cursorAt(tester, mouse, _underText(tester)), SystemMouseCursors.basic);
      expect(await _cursorAt(tester, mouse, _pageFoot(tester)), SystemMouseCursors.basic);
    });
  });

  testDesktop('a table’s cell shows the text cursor', (tester) async {
    await openPage(tester, doc([_table()]));
    final mouse = await _mouse(tester);
    final cell = tester.getCenter(find.text('A', findRichText: true).last);
    expect(await _cursorAt(tester, mouse, cell), SystemMouseCursors.text);
  });

  testDesktop('a typed cell of a folder shows the text cursor, one with a menu the hand', (
    tester,
  ) async {
    await _showProjectsAs(tester, 'table');
    final mouse = await _mouse(tester);
    Offset cell(String column) =>
        tester.getCenter(find.bySemanticsLabel(RegExp('^$column of Native app')));
    expect(await _cursorAt(tester, mouse, cell('Priority')), SystemMouseCursors.text);
    expect(await _cursorAt(tester, mouse, cell('Status')), SystemMouseCursors.click);
  });

  testDesktop('a sidebar row’s buttons show apart from the lit row', (tester) async {
    await pumpShell(tester);
    final palette = Palette.of(tester.element(find.text('Journal')));
    final mouse = await _mouse(tester);
    for (final label in ['Options for Journal', 'Add a page inside Journal']) {
      await _cursorAt(tester, mouse, tester.getCenter(_button(label)));
      expect(_fill(tester, _button(label)), palette.selected, reason: label);
    }
  });

  testDesktop('a board’s card lights up, and its ⋯ shows apart from it', (tester) async {
    await _showProjectsAs(tester, 'kanban');
    final card = _button('Open Native app');
    final menu = _button('Move Native app');
    final palette = Palette.of(tester.element(card));
    final mouse = await _mouse(tester);
    await _cursorAt(tester, mouse, tester.getCenter(card));
    expect(_fill(tester, card), palette.hover);

    await _cursorAt(tester, mouse, tester.getCenter(menu));
    expect(_fill(tester, card), palette.hover);
    expect(_fill(tester, menu), palette.selected);
  });

  for (final (name, palette) in [('light', Palette.light), ('dark', Palette.dark)]) {
    test('the deeper fill differs from every surface a button lies on, $name', () {
      for (final under in [palette.hover, palette.codeFill, palette.chip]) {
        expect(palette.selected, isNot(under));
      }
    });
  }
}
