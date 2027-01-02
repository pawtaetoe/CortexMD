// A tap below a link on a phone puts the cursor on an empty line under it, with the keyboard.
import 'dart:convert';

import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/keyboard_bar.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

Map<String, Object?> _pageLink(String target) => {
  'type': 'paragraph',
  'content': [
    {
      'type': 'wikilink',
      'attrs': {'target': target},
    },
  ],
};

Map<String, Object?> _webLink() => {
  'type': 'paragraph',
  'content': [
    {
      'type': 'text',
      'text': 'example',
      'marks': [
        {
          'type': 'link',
          'attrs': {'href': 'https://example.com'},
        },
      ],
    },
  ],
};

void main() {
  for (final (name, body, subPages) in [
    ('a sub-page row', [_pageLink('Journal/Day 1')], ['Day 1']),
    ('a listed sub-page', [p('text')], ['Day 1']),
    ('a listed sub-page on an empty page', [p('')], ['Day 1']),
    ('a link to another page', [_pageLink('Projects')], <String>[]),
    ('a web link', [_webLink()], <String>[]),
  ]) {
    // How far under the last row the tap lands: just below it, and near the screen's end.
    for (final near in [true, false]) {
      testWidgets('a tap ${near ? 'just' : 'far'} below $name types there', (tester) async {
        debugDefaultTargetPlatformOverride = TargetPlatform.android;
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.reset);
        try {
          final backend = FakeBackend()..bodies[editorPage] = jsonEncode(doc(body));
          for (final title in subPages) {
            backend.pages['local']!['Journal/$title.md'] = title;
          }
          await pumpShell(tester, backend: backend, size: const Size(390, 844));
          await shellWorkspace(tester).openPage(editorPage, 'Journal');
          await tester.pumpAndSettle();

          final page = tester.getRect(find.byType(EditorView));
          final editor = tester.widget<LineRow>(find.byType(LineRow).first).editor;
          var end = tester.getRect(find.byType(LineRow).last).bottom;
          for (final title in subPages) {
            for (final row in find.text(title).evaluate()) {
              final box = row.renderObject! as RenderBox;
              final bottom = box.localToGlobal(Offset(0, box.size.height)).dy;
              if (bottom > end) end = bottom;
            }
          }
          await tester.tapAt(Offset(page.left + 120, near ? end + 24 : page.bottom - 20));
          await tester.pumpAndSettle();

          final last = editor.lineAt(editor.lineCount - 1);
          expect(last.text, isEmpty);
          expect(editor.selection?.extent.line, last.id);
          expect(editor.handleOf(last.id)?.focusNode?.hasFocus, isTrue);
          expect(tester.testTextInput.isVisible, isTrue);
          final row = find.byWidgetPredicate((each) => each is LineRow && each.lineId == last.id);
          for (final title in subPages) {
            expect(
              tester.getRect(row).top,
              greaterThanOrEqualTo(tester.getRect(find.text(title).last).bottom - 1),
              reason: 'the cursor stands under the link',
            );
          }

          // Back puts the keyboard away and leaves the cursor; the next tap brings it again.
          tester.testTextInput.hide();
          final under = tester.getRect(row).bottom + 24;
          // The formatting bar stands at the foot while the cursor is in the text.
          final foot = tester.getRect(find.byType(KeyboardBar)).top - 20;
          await tester.tapAt(Offset(page.left + 120, near ? under : foot));
          await tester.pumpAndSettle();
          expect(tester.testTextInput.isVisible, isTrue, reason: 'the keyboard comes back');
        } finally {
          debugDefaultTargetPlatformOverride = null;
        }
      });
    }
  }
}
