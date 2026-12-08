// The block editor over the real app-core and md-codec, in a throwaway home folder:
// - An edit saves the Markdown md-codec writes for the document, and opening saves nothing.
// - Open, keystroke and selection change on a 5,000-line note against docs/05 §6's
//   budgets; BENCH_BUDGET_FACTOR=3 allows 3× on noisy machines.
// - With SHOT_DIR set, editor-selection.png and editor-edited.png are written there.
// Run in profile mode (README).
import 'dart:io';
import 'dart:ui' as ui;

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/inline.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/rust/api/page.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import 'support/frame_timer.dart';
import 'support/real_app.dart';

const _settle = Duration(milliseconds: 300);
const _notes = 10;
const _rounds = 20;

const _budgets = {'Open a 5,000-line note': 200.0, 'Keystroke': 16.0, 'Selection change': 16.0};

const _sample = '''# Round trip

A paragraph with **bold**, *italic*, `code`, ~~strike~~ and a [[Journal]] link.

- one
- two
  - nested

1. first
2. second

- [ ] open task
- [x] done task

> A quote
> over two lines.

```js
const a = 1;
```

| a | b |
| --- | --- |
| 1 | 2 |
''';

// A note of 5,000 Markdown lines: headings, marked text, links, nested lists and tasks.
String _bigNote(int number) {
  final out = StringBuffer('# Note $number\n');
  // Ten lines a round after the title's one: 5,001 lines.
  for (var i = 0; i < 500; i++) {
    out
      ..writeln()
      ..writeln('## Section $i')
      ..writeln()
      ..writeln('Paragraph $i with **bold**, *italic*, `code` and a [[Page $i]] link.')
      ..writeln()
      ..writeln('- bullet $i a')
      ..writeln('- bullet $i b')
      ..writeln('  - nested $i')
      ..writeln()
      ..writeln('- [ ] task $i');
  }
  return out.toString();
}

double _budgetFactor() {
  final value = Platform.environment['BENCH_BUDGET_FACTOR'];
  final factor = value == null ? 1.0 : double.tryParse(value);
  if (factor == null || factor < 1) {
    throw ArgumentError('BENCH_BUDGET_FACTOR must be a number of at least 1, not "$value"');
  }
  return factor;
}

EditorController? _shownEditor() {
  final rows = find.byType(LineRow).evaluate();
  return rows.isEmpty ? null : (rows.first.widget as LineRow).editor;
}

Future<EditorController> _open(WidgetTester tester, Workspace workspace, String path) async {
  await workspace.openPage(path, path.replaceAll('.md', ''));
  await tester.pump(_settle);
  return _shownEditor()!;
}

// What typing `typed` at the caret leaves in the focused line, as EditableText reports it.
void _type(EditorController editor, String typed) {
  final at = editor.selection!.extent;
  final handle = editor.handleOf(at.line)!;
  final text = handle.controller!.text;
  handle.editableKey.currentState!.userUpdateTextEditingValue(
    TextEditingValue(
      text: text.substring(0, at.offset) + typed + text.substring(at.offset),
      selection: TextSelection.collapsed(offset: at.offset + typed.length),
    ),
    SelectionChangedCause.keyboard,
  );
}

Future<void> _caret(WidgetTester tester, EditorController editor, int index, int offset) async {
  editor.setSelection(DocSelection.collapsed(DocPosition(editor.idAt(index), offset)));
  await tester.pump(_settle);
}

Future<void> _shoot(GlobalKey boundary, String path) async {
  final render = boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  final image = await render.toImage();
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  File(path).writeAsBytesSync(png!.buffer.asUint8List());
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;

  testWidgets('an edit saves the Markdown md-codec writes, and opening saves nothing', (
    tester,
  ) async {
    final home = throwawayHome();
    final file = File('${home.path}/CortexMD/Round trip.md')..writeAsStringSync(_sample);
    final workspace = await startRealApp(tester, home);

    final editor = await _open(tester, workspace, 'Round trip.md');
    await tester.pump(const Duration(seconds: 2));
    expect(file.readAsStringSync(), _sample);

    final paragraph = editor.document.lines.indexWhere((line) => line.text.startsWith('A para'));
    await _caret(tester, editor, paragraph, editor.lineAt(paragraph).length);
    _type(editor, ' More');
    await tester.pump();
    editor.toggleMark(Mark.bold);
    _type(editor, '!');
    await tester.pump();
    editor.splitLineAtCaret();
    await tester.pump(_settle);
    _type(editor, '- ');
    await tester.pump();
    _type(editor, 'new item');
    final deadline = DateTime.now().add(const Duration(seconds: 10));
    while (file.readAsStringSync() == _sample && DateTime.now().isBefore(deadline)) {
      await tester.pump(const Duration(milliseconds: 200));
    }
    await tester.pump(const Duration(seconds: 2));

    final written = file.readAsStringSync();
    expect(written, markdownOf(docJson: editor.toJsonString()));
    expect(written, contains('[[Journal]] link. More**!**'));
    expect(written, contains('- new item'));
    // md-codec pads table cells; the table was read and written back whole.
    expect(written, contains('| 1   | 2   |'));
  });

  testWidgets('a 5,000-line note opens, types and selects within budget', (tester) async {
    final factor = _budgetFactor();
    final home = throwawayHome();
    for (var number = 0; number < _notes; number++) {
      File('${home.path}/CortexMD/Big $number.md').writeAsStringSync(_bigNote(number));
    }
    final workspace = await startRealApp(tester, home);
    final timer = FrameTimer();

    for (var number = 0; number < _notes; number++) {
      await timer.time(
        'Open a 5,000-line note',
        () => workspace.openPage('Big $number.md', 'Big $number'),
        // The first frame holding the note's editor, as the page fades in over the last.
        () => find
            .byWidgetPredicate(
              (widget) => widget is LineRow && widget.editor.lineAt(0).text == 'Note $number',
            )
            .evaluate()
            .isNotEmpty,
      );
      await tester.pump(_settle);
    }
    final editor = _shownEditor()!;
    // ignore: avoid_print
    print('The note opened as ${editor.lineCount} lines.');

    final paragraph = editor.document.lines.indexWhere((line) => line.text.startsWith('Para'));
    await _caret(tester, editor, paragraph, editor.lineAt(paragraph).length);
    for (var round = 0; round < _rounds; round++) {
      final expected = editor.lineAt(paragraph).length + 1;
      await timer.time(
        'Keystroke',
        () => _type(editor, 'x'),
        () => editor.lineAt(paragraph).length == expected,
      );
      await tester.pump(_settle);
    }

    final anchor = DocPosition(editor.idAt(paragraph), 4);
    for (var round = 0; round < _rounds; round++) {
      final target = DocSelection(anchor, DocPosition(editor.idAt(paragraph + 2 + round % 3), 3));
      await timer.time(
        'Selection change',
        () => editor.setSelection(target),
        () => editor.selection == target,
      );
      await tester.pump(_settle);
    }

    final samples = await timer.collect();
    final over = <String>[];
    final table = StringBuffer()
      ..writeln('Editor on a 5,000-line note, ms (budget ×$factor):')
      ..writeln('| Interaction | Rounds | p50 | p95 | Budget (p95) | |')
      ..writeln('| :--- | ---: | ---: | ---: | ---: | :--- |');
    for (final MapEntry(key: label, value: budget) in _budgets.entries) {
      final times = samples[label]!;
      final p50 = percentile(times, 0.5);
      final p95 = percentile(times, 0.95);
      final ok = p95 <= budget * factor;
      if (!ok) over.add(label);
      table.writeln(
        '| $label | ${times.length} | ${p50.toStringAsFixed(1)} | ${p95.toStringAsFixed(1)} '
        '| < ${budget.toStringAsFixed(0)} | ${ok ? 'within' : 'OVER'} |',
      );
    }
    // ignore: avoid_print
    print(table);
    expect(over, isEmpty, reason: 'p95 over budget: ${over.join(', ')}');
  }, timeout: const Timeout(Duration(minutes: 10)));

  final shots = Platform.environment['SHOT_DIR'];
  testWidgets('screenshots of the editor', (tester) async {
    final home = throwawayHome();
    File('${home.path}/CortexMD/Round trip.md').writeAsStringSync(_sample);
    final boundary = GlobalKey();
    final workspace = await startRealApp(tester, home, boundary: boundary);
    final editor = await _open(tester, workspace, 'Round trip.md');

    final paragraph = editor.document.lines.indexWhere((line) => line.text.startsWith('A para'));
    editor.setSelection(
      DocSelection(
        DocPosition(editor.idAt(paragraph), 12),
        DocPosition(editor.idAt(paragraph + 3), 3),
      ),
    );
    await tester.pump(_settle);
    await _shoot(boundary, '$shots/editor-selection.png');

    await _caret(tester, editor, paragraph, editor.lineAt(paragraph).length);
    _type(editor, ' Edited here.');
    await tester.pump();
    editor.splitLineAtCaret();
    await tester.pump(_settle);
    for (final typed in ['## ', 'A new heading']) {
      _type(editor, typed);
      await tester.pump();
    }
    editor.splitLineAtCaret();
    await tester.pump(_settle);
    for (final typed in ['[] ', 'A new task']) {
      _type(editor, typed);
      await tester.pump();
    }
    await tester.pump(_settle);
    await _shoot(boundary, '$shots/editor-edited.png');
  }, skip: shots == null);
}
