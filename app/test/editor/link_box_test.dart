// The link box: it shows the address the selected text links to, takes the link off only from
// its button, and stays with what is typed in it as the page is merged or replaced.
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/floating_menu.dart';
import 'package:cortexmd/src/editor/widgets/panel_editors.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

const _docs = 'https://docs.example.com/guide';
const _new = 'https://new.example.com';
const _scheme = 'Links start with http://, https:// or mailto:';
const _gone = 'The text you selected has changed. Copy the link, then select the text again.';

Map<String, Object?> _linked(String value, String href, {String? title}) => {
  ...text(value),
  'marks': [
    {
      'type': 'link',
      'attrs': {'href': href, 'title': ?title},
    },
  ],
};

// "Read the guide today", with "guide" a link.
Map<String, Object?> _page({String? title}) => doc([
  node('paragraph', [text('Read the '), _linked('guide', _docs, title: title), text(' today')]),
]);

// The address of each run of the first line that links, by its text.
Map<String, String> _links(EditorController editor) => {
  for (final run in editor.lineAt(0).inline.runs)
    for (final mark in run.marks)
      if (mark.type == 'link') run.text: mark.attrs!['href']! as String,
};

final _field = find.descendant(of: find.byType(LinkEditor), matching: find.byType(TextField));

TextEditingController _typed(WidgetTester tester) => tester.widget<TextField>(_field).controller!;

Future<void> _openBox(
  WidgetTester tester,
  EditorController editor,
  int from,
  int to, {
  int line = 0,
}) async {
  final id = editor.idAt(line);
  editor.setSelection(DocSelection(DocPosition(id, from), DocPosition(id, to)));
  await tester.pumpAndSettle();
  await press(tester, LogicalKeyboardKey.keyK, control: true);
  await tester.pumpAndSettle();
  expect(_field, findsOneWidget);
}

Future<void> _enter(WidgetTester tester) async {
  await tester.testTextInput.receiveAction(TextInputAction.done);
  await tester.pumpAndSettle();
}

void main() {
  group('on a link', () {
    testWidgets('shows its address, all selected', (tester) async {
      final (editor, _) = await openPage(tester, _page());
      await _openBox(tester, editor, 9, 14);
      expect(_typed(tester).text, _docs);
      expect(
        _typed(tester).selection,
        const TextSelection(baseOffset: 0, extentOffset: _docs.length),
      );
    });

    testWidgets('Enter straight away leaves it, its title too', (tester) async {
      final body = _page(title: 'The guide');
      final (editor, _) = await openPage(tester, body);
      await _openBox(tester, editor, 9, 14);
      await _enter(tester);
      expect(_field, findsNothing);
      expect(bodyOf(editor), body);
      expect(editor.canUndo, isFalse);
    });

    testWidgets('Enter on the emptied box leaves it', (tester) async {
      final (editor, _) = await openPage(tester, _page());
      await _openBox(tester, editor, 9, 14);
      await tester.enterText(_field, '');
      await _enter(tester);
      expect(_field, findsNothing);
      expect(_links(editor), {'guide': _docs});
    });

    testWidgets('a new address takes its place', (tester) async {
      final (editor, _) = await openPage(tester, _page());
      await _openBox(tester, editor, 9, 14);
      await tester.enterText(_field, ' $_new ');
      await _enter(tester);
      expect(_links(editor), {'guide': _new});
    });

    testWidgets('Remove link takes it off, and one Undo brings it back', (tester) async {
      final body = _page();
      final (editor, _) = await openPage(tester, body);
      await _openBox(tester, editor, 9, 14);
      await tester.tap(find.text('Remove link'));
      await tester.pumpAndSettle();
      expect(_field, findsNothing);
      expect(_links(editor), isEmpty);
      editor.undo();
      await tester.pump();
      expect(bodyOf(editor), body);
    });

    testWidgets('Tab reaches Remove link, and Esc closes from there', (tester) async {
      final (editor, _) = await openPage(tester, _page());
      await _openBox(tester, editor, 9, 14);
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
      final focused = FocusManager.instance.primaryFocus!.context!;
      expect(focused.findAncestorWidgetOfExactType<LabelButton>()?.label, 'Remove link');
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(_field, findsNothing);
      expect(_links(editor), {'guide': _docs});
    });

    testWidgets('its field is one stop for Shift+Tab, with none empty before it', (tester) async {
      final (editor, _) = await openPage(tester, _page());
      await _openBox(tester, editor, 9, 14);
      BuildContext focused() => FocusManager.instance.primaryFocus!.context!;
      expect(focused().findAncestorWidgetOfExactType<TextField>(), isNotNull);
      await press(tester, LogicalKeyboardKey.tab, shift: true);
      expect(focused().findAncestorWidgetOfExactType<MenuCard>(), isNull);
    });
  });

  group('on text only partly a link', () {
    testWidgets('shows the address, and Enter puts all of the text on it', (tester) async {
      final (editor, _) = await openPage(tester, _page());
      await _openBox(tester, editor, 5, 14);
      expect(_typed(tester).text, _docs);
      await _enter(tester);
      expect(_links(editor), {'the guide': _docs});
    });

    testWidgets('Remove link takes off the part that is', (tester) async {
      final (editor, _) = await openPage(tester, _page());
      await _openBox(tester, editor, 5, 16);
      await tester.tap(find.text('Remove link'));
      await tester.pumpAndSettle();
      expect(_links(editor), isEmpty);
    });
  });

  testWidgets('two links show no address, and Enter leaves both', (tester) async {
    final body = doc([
      node('paragraph', [_linked('one', _docs), text(' and '), _linked('two', _new)]),
    ]);
    final (editor, _) = await openPage(tester, body);
    await _openBox(tester, editor, 0, 11);
    expect(_typed(tester).text, isEmpty);
    expect(find.text('Remove link'), findsOneWidget);
    await _enter(tester);
    expect(bodyOf(editor), body);
  });

  group('on plain text', () {
    testWidgets('is empty, with no Remove link, and makes a link', (tester) async {
      final (editor, _) = await openPage(tester, _page());
      await _openBox(tester, editor, 0, 4);
      expect(_typed(tester).text, isEmpty);
      expect(find.text('Remove link'), findsNothing);
      await tester.enterText(_field, _new);
      await _enter(tester);
      expect(_links(editor), {'Read': _new, 'guide': _docs});
    });

    testWidgets('Enter with nothing typed closes it', (tester) async {
      final (editor, _) = await openPage(tester, _page());
      await _openBox(tester, editor, 0, 4);
      await _enter(tester);
      expect(_field, findsNothing);
      expect(editor.canUndo, isFalse);
    });

    for (final (typed, link) in [
      ('example.com', 'https://example.com'),
      (' docs.example.com:8080/a?b=c#d ', 'https://docs.example.com:8080/a?b=c#d'),
      ('http://example.com', 'http://example.com'),
      ('mailto:ada@example.com', 'mailto:ada@example.com'),
    ]) {
      testWidgets('“$typed” links to $link', (tester) async {
        final (editor, _) = await openPage(tester, _page());
        await _openBox(tester, editor, 0, 4);
        await tester.enterText(_field, typed);
        await _enter(tester);
        expect(_links(editor)['Read'], link);
      });
    }

    for (final typed in [
      'javascript:alert(1)',
      'javascript.example:alert(1)',
      'data:text/html,x',
      'file:///etc/hosts',
      'notes.md',
      'notes.md#part',
      '#part',
      'two words.com',
    ]) {
      testWidgets('“$typed” is refused, and says how links start', (tester) async {
        final (editor, _) = await openPage(tester, _page());
        await _openBox(tester, editor, 0, 4);
        await tester.enterText(_field, typed);
        await _enter(tester);
        expect(find.text(_scheme), findsOneWidget);
        expect(_typed(tester).text, typed);
      });
    }
  });

  // In two parts, as a page crossing the phone's width gets a new editor.
  for (final scale in [1.0, 1.5, 2.0]) {
    for (final (from, to) in [(320, 760), (768, 2560)]) {
      testWidgets('is whole from $from to $to wide, text at ${scale}x', (tester) async {
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        // Only the box is judged here, not the page behind it.
        final faults = <String>[];
        final report = FlutterError.onError;
        FlutterError.onError = (details) {
          final words = details.toString();
          if (words.contains('panel_editors.dart')) faults.add(words);
        };
        try {
          final (editor, _) = await openPage(tester, _page());
          tester.view.physicalSize = Size(from.toDouble(), 900);
          await tester.pumpAndSettle();
          final shown = shellWorkspace(tester).pages.editorOf(editorPage) ?? editor;
          await _openBox(tester, shown, 9, 14);
          await tester.enterText(_field, 'notes.md');
          await _enter(tester);
          for (var width = from; width <= to; width += 40) {
            tester.view.physicalSize = Size(width.toDouble(), 900);
            await tester.pumpAndSettle();
            final box = tester.getRect(find.byType(LinkEditor));
            expect(box.left, greaterThanOrEqualTo(0), reason: '$width');
            expect(box.right, lessThanOrEqualTo(width), reason: '$width');
            // Large text scrolls in the box.
            for (final part in [_field, find.text(_scheme), find.text('Remove link')]) {
              await tester.ensureVisible(part);
              await tester.pump();
              final rect = tester.getRect(part);
              expect(box.expandToInclude(rect), box, reason: '$width');
            }
          }
        } finally {
          FlutterError.onError = report;
        }
        expect(faults, isEmpty);
      });
    }
  }

  group('as the page is replaced under it', () {
    final before = doc([p('Top.'), p('Same.'), p('Read the guide.'), p('Same.')]);

    // An address half typed for "guide", in the third line.
    Future<(EditorController, FakeBackend)> typing(WidgetTester tester) async {
      final (editor, backend) = await openPage(tester, before);
      await _openBox(tester, editor, 9, 14, line: 2);
      await tester.enterText(_field, 'https://new');
      return (editor, backend);
    }

    Future<void> changed(WidgetTester tester, FakeBackend backend, List<String> lines) async {
      backend
        ..revs[editorPage] = 'rev-elsewhere'
        ..bodies[editorPage] = jsonEncode(doc([for (final line in lines) p(line)]))
        ..eventSink.add(AppEvent(name: 'vault-changed', payload: jsonEncode([editorPage])));
      await tester.pumpAndSettle();
    }

    for (final (name, lines, at) in [
      ('above', ['Top.', 'Added.', 'Same.', 'Read the guide.', 'Same.'], 3),
      ('below', ['Top.', 'Same.', 'Read the guide.', 'Same.', 'Added.'], 2),
      ('above and below', ['New top.', 'Same.', 'Read the guide.', 'Same, changed.'], 2),
    ]) {
      testWidgets('keeps what is typed and links the same text, changed $name', (tester) async {
        final (editor, backend) = await typing(tester);
        await changed(tester, backend, lines);
        expect(editor.lineCount, lines.length);
        expect(_typed(tester).text, 'https://new');
        // The keyboard is still in the box.
        tester.testTextInput.enterText(_new);
        await _enter(tester);
        expect(_field, findsNothing);
        final linked = [
          for (final run in editor.lineAt(at).inline.runs)
            if (run.marks.isNotEmpty) (run.text, run.marks.single.attrs!['href']),
        ];
        expect(linked, [('guide', _new)]);
      });
    }

    testWidgets('keeps what is typed once the text is gone, and says so', (tester) async {
      final (editor, backend) = await typing(tester);
      await changed(tester, backend, ['Top.', 'Same.', 'Rewritten.', 'Same.']);
      final body = bodyOf(editor);
      await tester.enterText(_field, _new);
      await _enter(tester);
      expect(find.text(_gone), findsOneWidget);
      expect(_typed(tester).text, _new);
      expect(bodyOf(editor), body);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(_field, findsNothing);
    });

    testWidgets('keeps what is typed as a save merges', (tester) async {
      final (editor, backend) = await openPage(tester, before);
      await caret(tester, editor, 0, 4);
      await typeInto(tester, 'Top, typed.', 11);
      backend.saveMerges.add(
        jsonEncode(doc([p('Top, typed.'), p('Same.'), p('Read the guide.'), p('Elsewhere.')])),
      );
      final id = editor.idAt(2);
      editor.setSelection(DocSelection(DocPosition(id, 14), DocPosition(id, 9)));
      await tester.pump(const Duration(milliseconds: 100));
      await press(tester, LogicalKeyboardKey.keyK, control: true);
      await tester.enterText(_field, _new);
      await tester.pump(const Duration(seconds: 1));
      await tester.pumpAndSettle();
      expect(editor.lineAt(3).text, 'Elsewhere.');
      expect(_typed(tester).text, _new);
      await _enter(tester);
      expect(editor.lineAt(2).inline.runs[1].marks.single.attrs, {'href': _new});
      await shellWorkspace(tester).pages.saveAll();
      expect(backend.saved.last, contains(_new));
    });

    testWidgets('any other panel still closes', (tester) async {
      final (editor, backend) = await openPage(tester, before);
      await caret(tester, editor, 2, 0);
      await press(tester, LogicalKeyboardKey.slash, control: true);
      await tester.pumpAndSettle();
      if (editor.panel.value == null) fail('No block menu opened.');
      await changed(tester, backend, ['Top.']);
      expect(editor.panel.value, isNull);
    });
  });
}
