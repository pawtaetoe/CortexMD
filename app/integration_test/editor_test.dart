// The block editor over the real app-core and md-codec, in a throwaway home folder:
// - An edit saves the Markdown md-codec writes for the document (underline as `<u>`), and
//   opening saves nothing.
// - Open, keystroke, selection change, toolbar and slash menu on a 5,000-line note against
//   docs/05 §6's budgets, and math and Mermaid render times (no budget yet);
//   BENCH_BUDGET_FACTOR=3 allows 3× on noisy machines.
// - A keystroke with spell check on, and the check of the lines in view, on the same note.
// - A page embed's update after its page's file changes (no budget yet).
// - With SHOT_DIR set, editor-selection.png, editor-edited.png, and the slash menu,
//   toolbar, rich blocks, spelling menu, a page embed and Mentioned in in light and dark
//   are written there.
// Run in profile mode (README).
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/inline.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/spell/speller.dart';
import 'package:cortexmd/src/editor/widgets/editor_overlay.dart';
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/format_toolbar.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/editor/widgets/threads_panel.dart';
import 'package:cortexmd/src/rust/api/page.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/rust/api/spell.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import 'support/frame_timer.dart';
import 'support/real_app.dart';

const _settle = Duration(milliseconds: 300);
const _notes = 10;
const _rounds = 20;

// p95 budgets in ms, as docs/05 §6 sets them.
const _budgets = <String, double?>{
  'Open a 5,000-line note': 200,
  'Keystroke': 16,
  'Selection change': 16,
  'Toolbar shown': 16,
  'Slash menu open': 50,
  'Math render': 25,
  'Mermaid render': 120,
};

// Reported only: docs/05 §6 sets no budget for these.
const _fileBudgets = <String, double?>{'Thread open': null, 'Image paste': null};
// From the embedded page's file changing on disk (the vault's watcher and change event
// included) to the embed showing it.
const _embedBudgets = <String, double?>{'Embed update after its page changes': null};

// A page embedding a section of another, and pages naming it without a link.
const _garden = '''# Garden plan

What goes in this spring.

![[Beds#Raised beds]]

Last line.
''';

const _beds = '''# Beds

## Raised beds

- Tomatoes and basil in the south bed
- Lettuce under the netting
- Beans up the trellis

Water every other evening.

## Paths

Gravel, not bark.
''';

const _mentioning = {
  'Sunday.md': '# Sunday\n\nWalked through the garden plan with Sam before lunch.\n',
  'Seeds.md': '# Seeds\n\nOrder these before the Garden plan is final.\n\nSee also [[Beds]].\n',
};

// A keystroke with each check's result drawn before the next, under the keystroke budget;
// the check itself (on a bridge worker) is reported only.
const _spellBudgets = <String, double?>{
  'Keystroke, spell check on': 16,
  'Spell check of the lines in view': null,
};

// The checker spelling is on with, timing each check of the lines in view.
class _TimedSpeller implements Speller {
  _TimedSpeller(this._inner, this.times);

  final Speller _inner;
  final List<double> times;
  var checks = 0;

  @override
  Future<List<LineMisspellings>> check(List<SpellLine> lines) async {
    final clock = Stopwatch()..start();
    final found = await _inner.check(lines);
    times.add(clock.elapsedMicroseconds / 1000);
    checks++;
    return found;
  }

  @override
  Future<List<String>> suggest(String word) => _inner.suggest(word);

  @override
  Future<void> add(String word) => _inner.add(word);

  @override
  void ignore(String word) => _inner.ignore(word);
}

const _misspelled = '''# Spelling

A paragraph with a mispeled word, `code` and a [[Journal]] link.

Last line.
''';

// A note with an agent's suggestion on a passage, a reply to it, and an embedded PDF.
const _reviewed = '''# Launch notes

The editor ships when <mark data-c="c1">every block round-trips</mark> through md-codec.

![[paper.pdf]]

Last line.

<!-- cortex-review:start -->
## Agent Review

### [c1] “every block round-trips” (`mode: suggest` · `status: open`)
> **Agent:** Say which blocks; tables and callouts were the hard ones.
```diff
- every block round-trips
+ every block, tables and callouts too, round-trips
```
> **User:** Fair, I'll name them.
<!-- cortex-review:end -->
''';

const _rich = r'''# Blocks

Euler wrote $e^{i\pi} + 1 = 0$ in a line, and water is $\ce{H2O}$.

$$
\int_0^1 x^2\,dx = \frac{1}{3}
$$

```mermaid
flowchart LR
  A[Write] --> B{Review}
  B -->|ok| C[Publish]
  B -->|changes| A
```

| Part | State |
| --- | --- |
| Editor | Done |
| Bench | Running |

> [!TIP] A callout
> With a line of text.

Last line.
''';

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

// The focused line's text set to `text`, the caret at its end.
void _setLine(EditorController editor, String text) {
  final handle = editor.handleOf(editor.selection!.extent.line)!;
  handle.editableKey.currentState!.userUpdateTextEditingValue(
    TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    ),
    SelectionChangedCause.keyboard,
  );
}

// Runs the slash menu's `label` item from an empty line at `index`; the new block's line.
Future<int> _slash(WidgetTester tester, EditorController editor, int index, String label) async {
  await _caret(tester, editor, index, 0);
  _type(editor, '/');
  await tester.pump(_settle);
  final items = editor.inlineMenu.value!.items;
  editor.runMenu(items.indexWhere((item) => item.label == label));
  await tester.pump(_settle);
  return editor.idAt(index);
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

int _embeds(EditorController editor) =>
    editor.document.lines.where((line) => line.node?['type'] == 'fileEmbed').length;

// A 640×360 picture, different each round, as a PNG.
Future<Uint8List> _picture(int round) async {
  final recorder = ui.PictureRecorder();
  ui.Canvas(recorder)
    ..drawRect(const Rect.fromLTWH(0, 0, 640, 360), ui.Paint()..color = const Color(0xFF312E81))
    ..drawCircle(Offset(160 + round * 16.0, 180), 96, ui.Paint()..color = const Color(0xFFF59E0B))
    ..drawRect(
      const Rect.fromLTWH(380, 120, 180, 120),
      ui.Paint()..color = const Color(0xFF6366F1),
    );
  final image = await recorder.endRecording().toImage(640, 360);
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  return png!.buffer.asUint8List();
}

// A one-page PDF, A4, of grey bars standing for lines of text under a dark title bar.
Uint8List _pdf() {
  final content = StringBuffer('0.15 0.15 0.2 rg 72 740 300 28 re f\n0.6 0.6 0.65 rg\n');
  for (var line = 0; line < 22; line++) {
    content.writeln('72 ${690 - line * 26} ${line % 5 == 4 ? 260 : 450} 10 re f');
  }
  final stream = content.toString();
  final objects = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R >>',
    '<< /Length ${stream.length} >>\nstream\n${stream}endstream',
  ];
  final pdf = StringBuffer('%PDF-1.4\n');
  final offsets = <int>[];
  for (var index = 0; index < objects.length; index++) {
    offsets.add(pdf.length);
    pdf.write('${index + 1} 0 obj\n${objects[index]}\nendobj\n');
  }
  final xref = pdf.length;
  pdf.write('xref\n0 ${objects.length + 1}\n0000000000 65535 f \n');
  for (final offset in offsets) {
    pdf.write('${offset.toString().padLeft(10, '0')} 00000 n \n');
  }
  pdf.write('trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n$xref\n%%EOF\n');
  return Uint8List.fromList(pdf.toString().codeUnits);
}

// `paper.pdf` where embeds look for files: the vault's `.attachments` folder.
void _attachPdf(Directory home) {
  File('${home.path}/CortexMD/.attachments/paper.pdf')
    ..createSync(recursive: true)
    ..writeAsBytesSync(_pdf());
}

// Each label's p50 and p95 against `budgets` (×`factor`), printed as a table; fails on any
// p95 over budget.
void _report(
  String title,
  Map<String, double?> budgets,
  Map<String, List<double>> samples,
  double factor,
) {
  final over = <String>[];
  final table = StringBuffer()
    ..writeln('$title, ms (budget ×$factor):')
    ..writeln('| Interaction | Rounds | p50 | p95 | Budget (p95) | |')
    ..writeln('| :--- | ---: | ---: | ---: | ---: | :--- |');
  for (final MapEntry(key: label, value: budget) in budgets.entries) {
    final times = samples[label]!;
    final p50 = percentile(times, 0.5);
    final p95 = percentile(times, 0.95);
    final ok = budget == null || p95 <= budget * factor;
    if (!ok) over.add(label);
    table.writeln(
      '| $label | ${times.length} | ${p50.toStringAsFixed(1)} | ${p95.toStringAsFixed(1)} '
      '| ${budget == null ? '—' : '< ${budget.toStringAsFixed(0)}'} '
      '| ${budget == null
          ? ''
          : ok
          ? 'within'
          : 'OVER'} |',
    );
  }
  // ignore: avoid_print
  print(table);
  expect(over, isEmpty, reason: 'p95 over budget: ${over.join(', ')}');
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
    final words = editor.idAt(paragraph);
    editor.setSelection(DocSelection(DocPosition(words, 2), DocPosition(words, 11)));
    await tester.pump(_settle);
    editor.toggleMark(Mark.underline);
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
    expect(written, contains('A <u>paragraph</u> with'));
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

    // Words selected in one line, from a caret: the toolbar placed over them.
    final toolbar = find.byType(ToolbarCard);
    for (var round = 0; round < _rounds; round++) {
      await _caret(tester, editor, paragraph, 0);
      final id = editor.idAt(paragraph);
      await timer.time(
        'Toolbar shown',
        () => editor.setSelection(DocSelection(DocPosition(id, 0), DocPosition(id, 4 + round % 5))),
        () => toolbar.evaluate().isNotEmpty,
      );
      await tester.pump(_settle);
    }

    // An empty line under the paragraph, for the slash menu and the blocks it puts in.
    await _caret(tester, editor, paragraph, editor.lineAt(paragraph).length);
    editor.splitLineAtCaret();
    await tester.pump(_settle);
    final empty = paragraph + 1;
    final slashMenu = find.byType(SlashMenuCard);
    for (var round = 0; round < _rounds; round++) {
      await _caret(tester, editor, empty, 0);
      await timer.time(
        'Slash menu open',
        () => _type(editor, '/'),
        () => slashMenu.evaluate().isNotEmpty,
      );
      await tester.pump(_settle);
      editor.closeMenu();
      _setLine(editor, '');
      await tester.pump(_settle);
    }

    // A new TeX each round, so none is laid out already.
    final math = await _slash(tester, editor, empty, 'Math equation');
    for (var round = 0; round < _rounds; round++) {
      final tex = '\\sum_{k=1}^{${round + 2}} \\frac{k^2}{\\sqrt{k + $round}}';
      await timer.time(
        'Math render',
        () => editor.replaceAtom(math, {
          'type': 'blockMath',
          'attrs': {'latex': tex},
        }),
        () => find
            .byWidgetPredicate(
              (widget) => widget is Semantics && widget.properties.label == 'Equation $tex',
            )
            .evaluate()
            .isNotEmpty,
      );
      await tester.pump(_settle);
    }

    // A new diagram each round, drawn on a bridge worker, until its picture is in the page.
    // The math took the empty line's place, which now follows it.
    final diagram = await _slash(tester, editor, empty + 1, 'Diagram');
    for (var round = 0; round < _rounds; round++) {
      final source = 'flowchart TD\n  A$round[Start] --> B{Check $round}\n  B --> C[Done]';
      final before = find
          .byType(SvgPicture)
          .evaluate()
          .map((element) => element.widget.key)
          .toSet();
      await timer.time(
        'Mermaid render',
        () => editor.replaceAtom(diagram, {
          'type': 'codeBlock',
          'attrs': {'language': 'mermaid'},
          'content': [
            {'type': 'text', 'text': source},
          ],
        }),
        () => find
            .byType(SvgPicture)
            .evaluate()
            .any((element) => !before.contains(element.widget.key)),
      );
      await tester.pump(_settle);
    }

    _report('Editor on a 5,000-line note', _budgets, await timer.collect(), factor);
  }, timeout: const Timeout(Duration(minutes: 10)));

  testWidgets('spell check keeps a keystroke on a 5,000-line note within budget', (tester) async {
    final factor = _budgetFactor();
    final home = throwawayHome();
    File('${home.path}/CortexMD/Big 0.md').writeAsStringSync(_bigNote(0));
    final workspace = await startRealApp(tester, home);
    final editor = await _open(tester, workspace, 'Big 0.md');
    final timer = FrameTimer();
    final spelling = workspace.spelling.speller;
    while (spelling.value == null) {
      await tester.pump(_settle);
    }
    final real = spelling.value!;

    // A new checker each round: every line in view is checked again.
    final checkTimes = <double>[];
    for (var round = 0; round < _rounds; round++) {
      final timed = _TimedSpeller(real, checkTimes);
      spelling.value = timed;
      while (timed.checks == 0) {
        await tester.pump(const Duration(milliseconds: 20));
      }
      await tester.pump(_settle);
    }
    // ignore: avoid_print
    print('Each check took ${editor.mountedLines.length} lines in view.');

    // Typing on, with each pause's check drawn before the next keystroke.
    final paragraph = editor.document.lines.indexWhere((line) => line.text.startsWith('Para'));
    await _caret(tester, editor, paragraph, editor.lineAt(paragraph).length);
    for (var round = 0; round < _rounds; round++) {
      final expected = editor.lineAt(paragraph).length + 1;
      await timer.time(
        'Keystroke, spell check on',
        () => _type(editor, round.isEven ? 'q' : ' '),
        () => editor.lineAt(paragraph).length == expected,
      );
      await tester.pump(const Duration(milliseconds: 600));
    }

    _report('Spell check on a 5,000-line note', _spellBudgets, {
      ...await timer.collect(),
      'Spell check of the lines in view': checkTimes,
    }, factor);
  }, timeout: const Timeout(Duration(minutes: 5)));

  testWidgets('a thread opens and an image pastes in', (tester) async {
    final factor = _budgetFactor();
    final home = throwawayHome();
    File('${home.path}/CortexMD/Reviewed.md').writeAsStringSync(_reviewed);
    _attachPdf(home);
    final workspace = await startRealApp(tester, home);
    final editor = await _open(tester, workspace, 'Reviewed.md');
    final timer = FrameTimer();

    final review = editor.review!;
    final focused = find.byWidgetPredicate((widget) => widget is ThreadCard && widget.focused);
    for (var round = 0; round < _rounds; round++) {
      await timer.time(
        'Thread open',
        () => review.show(focus: 'c1'),
        () => focused.evaluate().isNotEmpty,
      );
      await tester.pump(_settle);
      review.close();
      await tester.pump(_settle);
    }

    final files = tester.widget<EditorView>(find.byType(EditorView)).files!;
    final last = editor.document.lines.indexWhere((line) => line.text == 'Last line.');
    await _caret(tester, editor, last, 0);
    for (var round = 0; round < _rounds; round++) {
      final png = await _picture(round);
      final embeds = _embeds(editor) + 1;
      await timer.time(
        'Image paste',
        () => files.put([(name: null, size: () async => png.length, read: () async => png)]),
        () => _embeds(editor) == embeds && files.status.value == null,
      );
      await tester.pump(_settle);
    }
    _report('Threads and files on a short note', _fileBudgets, await timer.collect(), factor);
  }, timeout: const Timeout(Duration(minutes: 5)));

  testWidgets('a page embed shows its page again when the page changes', (tester) async {
    final factor = _budgetFactor();
    final home = throwawayHome();
    final target = File('${home.path}/CortexMD/Target.md')
      ..writeAsStringSync('# Target\n\nVersion 0.\n');
    File('${home.path}/CortexMD/Host.md')
        .writeAsStringSync('# Host\n\nAbove.\n\n![[Target]]\n\nBelow.\n');
    final workspace = await startRealApp(tester, home);
    await _open(tester, workspace, 'Host.md');
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Version 0.'), findsOneWidget);
    final timer = FrameTimer();

    for (var round = 1; round <= _rounds; round++) {
      final text = 'Version $round.';
      await timer.time(
        'Embed update after its page changes',
        () => target.writeAsStringSync('# Target\n\n$text\n'),
        () => find.text(text).evaluate().isNotEmpty,
      );
      await tester.pump(_settle);
    }
    _report('A page embed on a short note', _embedBudgets, await timer.collect(), factor);
  }, timeout: const Timeout(Duration(minutes: 5)));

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

  testWidgets('screenshots of the menus and rich blocks, light and dark', (tester) async {
    final home = throwawayHome();
    File('${home.path}/CortexMD/Blocks.md').writeAsStringSync(_rich);
    final boundary = GlobalKey();
    final workspace = await startRealApp(tester, home, boundary: boundary);
    final editor = await _open(tester, workspace, 'Blocks.md');
    final last = editor.document.lines.indexWhere((line) => line.text == 'Last line.');
    final euler = editor.document.lines.indexWhere((line) => line.text.startsWith('Euler'));

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      workspace.appearance.setTheme(theme);
      await tester.pump(_settle);
      // Mermaid draws on a bridge worker.
      await tester.pump(const Duration(seconds: 2));
      final name = theme.name;
      await _shoot(boundary, '$shots/editor-blocks-$name.png');

      final id = editor.idAt(euler);
      editor.setSelection(DocSelection(DocPosition(id, 0), DocPosition(id, 11)));
      await tester.pump(_settle);
      await _shoot(boundary, '$shots/editor-toolbar-$name.png');

      await _caret(tester, editor, last, editor.lineAt(last).length);
      editor.splitLineAtCaret();
      await tester.pump(_settle);
      _type(editor, '/');
      await tester.pump(_settle);
      await _shoot(boundary, '$shots/editor-slash-$name.png');
      editor.closeMenu();
      editor.undo();
      editor.undo();
      await tester.pump(_settle);
    }
  }, skip: shots == null);

  testWidgets('screenshots of a misspelling and its menu, light and dark', (tester) async {
    final home = throwawayHome();
    File('${home.path}/CortexMD/Spelling.md').writeAsStringSync(_misspelled);
    final boundary = GlobalKey();
    final workspace = await startRealApp(tester, home, boundary: boundary);
    final editor = await _open(tester, workspace, 'Spelling.md');
    final line = editor.document.lines.indexWhere((line) => line.text.startsWith('A para'));

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      workspace.appearance.setTheme(theme);
      // The dictionary opens and the lines in view are checked on a bridge worker.
      await tester.pump(const Duration(seconds: 1));
      final handle = editor.handleOf(editor.idAt(line))!;
      final start = handle.controller!.text.indexOf('mispeled');
      final render = handle.render!;
      final box = render
          .getBoxesForSelection(TextSelection(baseOffset: start, extentOffset: start + 8))
          .first
          .toRect();
      await tester.tapAt(
        render.localToGlobal(box.center),
        buttons: kSecondaryButton,
        kind: PointerDeviceKind.mouse,
      );
      await tester.pump(const Duration(seconds: 1));
      final name = theme.name;
      await _shoot(boundary, '$shots/editor-spelling-$name.png');
      editor.closePanel();
      await tester.pump(_settle);
    }
  }, skip: shots == null);

  testWidgets('screenshots of a thread, a PDF and a pasted image, light and dark', (tester) async {
    final home = throwawayHome();
    File('${home.path}/CortexMD/Reviewed.md').writeAsStringSync(_reviewed);
    _attachPdf(home);
    final boundary = GlobalKey();
    final workspace = await startRealApp(tester, home, boundary: boundary);
    final editor = await _open(tester, workspace, 'Reviewed.md');
    final files = tester.widget<EditorView>(find.byType(EditorView)).files!;
    final last = editor.document.lines.indexWhere((line) => line.text == 'Last line.');
    await _caret(tester, editor, last, 0);
    final png = await _picture(3);
    await files.put([(name: 'diagram.png', size: () async => png.length, read: () async => png)]);
    await tester.pump(const Duration(seconds: 1));

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      workspace.appearance.setTheme(theme);
      // The PDF's first page draws on a bridge worker.
      await tester.pump(const Duration(seconds: 2));
      final name = theme.name;
      await _shoot(boundary, '$shots/editor-files-$name.png');
      editor.review!.show(focus: 'c1');
      await tester.pump(_settle);
      await _shoot(boundary, '$shots/editor-thread-$name.png');
      editor.review!.close();
      await tester.pump(_settle);
    }
  }, skip: shots == null);

  testWidgets('screenshots of a page embed and Mentioned in, light and dark', (tester) async {
    final home = throwawayHome();
    File('${home.path}/CortexMD/Garden plan.md').writeAsStringSync(_garden);
    File('${home.path}/CortexMD/Beds.md').writeAsStringSync(_beds);
    for (final MapEntry(key: path, value: text) in _mentioning.entries) {
      File('${home.path}/CortexMD/$path').writeAsStringSync(text);
    }
    final boundary = GlobalKey();
    final workspace = await startRealApp(tester, home, boundary: boundary);
    await _open(tester, workspace, 'Garden plan.md');
    final lines = find.descendant(of: find.byType(EditorView), matching: find.byType(Scrollable));

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      workspace.appearance.setTheme(theme);
      await tester.pump(const Duration(seconds: 1));
      final name = theme.name;
      await _shoot(boundary, '$shots/editor-embed-$name.png');
      await tester.scrollUntilVisible(
        find.text('Pages that mention it'),
        300,
        scrollable: lines.first,
      );
      await tester.pump(_settle);
      // It stays open for the second theme.
      if (find.text('Link all').evaluate().isEmpty) {
        await _shoot(boundary, '$shots/editor-mentioned-in-folded.png');
        await tester.tap(find.text('Pages that mention it'));
        await tester.pump(_settle);
      }
      await _shoot(boundary, '$shots/editor-mentioned-in-$name.png');
      await tester.scrollUntilVisible(
        find.text('What goes in this spring.'),
        -300,
        scrollable: lines.first,
      );
      await tester.pump(_settle);
    }
  }, skip: shots == null);

  testWidgets('screenshots of a comment-only page, light and dark', (tester) async {
    final home = throwawayHome();
    File('${home.path}/CortexMD/Reviewed.md').writeAsStringSync(_reviewed);
    _attachPdf(home);
    final boundary = GlobalKey();
    final workspace = await startRealApp(
      tester,
      home,
      boundary: boundary,
      rights: const PageRights(access: EditAccess.comment, startsThreads: true),
    );
    final editor = await _open(tester, workspace, 'Reviewed.md');
    final line = editor.document.lines.indexWhere((line) => line.text.startsWith('The editor'));
    final id = editor.idAt(line);

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      workspace.appearance.setTheme(theme);
      await tester.pump(const Duration(seconds: 1));
      final name = theme.name;
      editor.setSelection(DocSelection(DocPosition(id, 4), DocPosition(id, 10)));
      await tester.pump(_settle);
      await _shoot(boundary, '$shots/editor-comment-only-$name.png');
      editor.review!.draft(editor.selectedPassage());
      await tester.pump(_settle);
      await _shoot(boundary, '$shots/editor-comment-draft-$name.png');
      editor.review!.close();
      await tester.pump(_settle);
    }
  }, skip: shots == null);
}
