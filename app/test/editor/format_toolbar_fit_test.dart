// The selection toolbar at the widths and text sizes of phones and tablets: every button takes a
// press, Comment included, and the selection stays in sight.
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/format_toolbar.dart';
import 'package:cortexmd/src/editor/widgets/keyboard_bar.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/shell_harness.dart';

const _scales = [1.0, 1.3, 2.0];

final _body = {
  'type': 'doc',
  'content': [
    for (final words in ['First line.', 'Second line.', 'Third line.', 'Fourth line.'])
      {
        'type': 'paragraph',
        'content': [
          {'type': 'text', 'text': words},
        ],
      },
  ],
};

// The page open on a touch screen with the first word of the third line selected.
Future<EditorController> _select(
  WidgetTester tester, {
  required Size size,
  required double scale,
  required EditAccess access,
}) async {
  tester.platformDispatcher.textScaleFactorTestValue = scale;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  final backend = FakeBackend()
    ..bodies[editorPage] = jsonEncode(_body)
    ..reviews[editorPage] = 'review'
    ..rights[editorPage] = PageRights(access: access, startsThreads: true);
  await pumpShell(tester, backend: backend, size: size);
  // Not from the sidebar, whose rows a low window scrolls out of reach.
  shellWorkspace(tester).openPage(editorPage, 'Journal');
  await tester.pumpAndSettle();
  // At a large text size the page's title fills a low window.
  if (find.byType(LineRow).evaluate().isEmpty) {
    await tester.dragFrom(size.bottomRight(const Offset(-200, -80)), const Offset(0, -200));
    await tester.pumpAndSettle();
  }
  final editor = tester.widget<LineRow>(find.byType(LineRow).first).editor;
  if (access == EditAccess.edit) await caret(tester, editor, 2, 0);
  final line = editor.idAt(2);
  editor.setSelection(DocSelection(DocPosition(line, 0), DocPosition(line, 5)));
  await tester.pumpAndSettle();
  return editor;
}

void main() {
  final android = TargetPlatformVariant.only(TargetPlatform.android);

  for (final scale in _scales) {
    for (final size in const [Size(768, 1024), Size(1024, 768), Size(800, 360)]) {
      testWidgets('every button can be pressed at ${size.width.toInt()} px wide and ${scale}x', (
        tester,
      ) async {
        final editor = await _select(tester, size: size, scale: scale, access: EditAccess.edit);
        for (final name in const [
          'Bold',
          'Italic',
          'Underline',
          'Strike',
          'Inline',
          'Link',
          'Math',
        ]) {
          expect(find.byTooltip(RegExp('^$name')).hitTestable(), findsOneWidget, reason: name);
        }
        expect(find.text('Turn into').hitTestable(), findsOneWidget);
        // A phone on its side is too low to hold both.
        if (size.height > 360) {
          final card = tester.getRect(find.byType(ToolbarCard));
          expect(card.overlaps(editor.selectionRect()!), isFalse);
        }

        await tester.tap(find.byTooltip('Comment'));
        await tester.pumpAndSettle();
        expect(find.text('“Third”'), findsOneWidget);
      }, variant: android);
    }

    for (final width in const [360.0, 390.0]) {
      testWidgets(
        'a phone comments on a page it may only comment on at ${width.toInt()} px and ${scale}x',
        (tester) async {
          await _select(tester, size: Size(width, 780), scale: scale, access: EditAccess.comment);
          await tester.tap(
            find.descendant(of: find.byType(ToolbarCard), matching: find.byTooltip('Comment')),
          );
          await tester.pumpAndSettle();
          expect(find.text('“Third”'), findsOneWidget);
        },
        variant: android,
      );

      testWidgets('a phone comments from the keyboard’s bar at ${width.toInt()} px and ${scale}x', (
        tester,
      ) async {
        await _select(tester, size: Size(width, 780), scale: scale, access: EditAccess.edit);
        expect(find.byType(ToolbarCard), findsNothing);
        final comment = find.descendant(
          of: find.byType(KeyboardBarRow),
          matching: find.byTooltip('Comment'),
        );
        await tester.scrollUntilVisible(
          comment,
          48,
          scrollable: find.descendant(
            of: find.byType(KeyboardBarRow),
            matching: find.byType(Scrollable),
          ),
        );
        await tester.pumpAndSettle();
        await tester.tap(comment);
        await tester.pumpAndSettle();
        expect(find.text('“Third”'), findsOneWidget);
      }, variant: android);
    }
  }
}
