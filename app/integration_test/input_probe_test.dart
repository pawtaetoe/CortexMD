// Real keyboard input into the editor (tool/input-probe.sh): each case opens a page of its
// own in a throwaway home, types its keys with xdotool on the probe's private X display,
// through GTK's input method and the platform's text input, then checks the line and the
// Markdown saved to disk. Prints an INPUT_CASE line per case.
// Skips unless INPUT_PROBE=1 and DISPLAY is INPUT_PROBE_DISPLAY, so it never types into
// another display. With INPUT_PROBE_IME=1 (fcitx5 pinyin running) it also types Chinese.
import 'dart:io';

import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import 'support/real_app.dart';

// One step: `type` sends text, `key` key names, `wait` only waits, `pinyin` turns fcitx5's
// pinyin engine on (`-o`) or off (`-c`).
typedef _Step = ({String tool, String arg});

_Step _type(String text) => (tool: 'type', arg: text);

_Step _key(String names) => (tool: 'key', arg: names);

const _Step _settle = (tool: 'wait', arg: '');

const _Step _pinyinOn = (tool: 'pinyin', arg: '-o');

const _Step _pinyinOff = (tool: 'pinyin', arg: '-c');

class _Case {
  const _Case(this.name, this.steps, this.markdown, {this.clipboard});

  final String name;
  final List<_Step> steps;
  // The page's Markdown once saved.
  final String markdown;
  // Put on the clipboard before the keys, for a paste.
  final String? clipboard;
}

final _cases = [
  _Case('heading 1', [_type('# dt')], '# dt\n'),
  _Case('heading 2', [_type('## dt')], '## dt\n'),
  _Case('heading 3', [_type('### dt')], '### dt\n'),
  _Case('bullet dash', [_type('- dt')], '- dt\n'),
  _Case('bullet star', [_type('* dt')], '- dt\n'),
  _Case('numbered', [_type('1. dt')], '1. dt\n'),
  _Case('numbered from 3', [_type('3. dt')], '3. dt\n'),
  _Case('quote', [_type('> dt')], '> dt\n'),
  _Case('to-do []', [_type('[] dt')], '- [ ] dt\n'),
  _Case('to-do [ ]', [_type('[ ] dt')], '- [ ] dt\n'),
  _Case('to-do [x]', [_type('[x] dt')], '- [x] dt\n'),
  _Case('code fence', [_type('```js dt')], '```js\ndt\n```\n'),
  _Case('code fence, no language', [_type('``` dt')], '```\ndt\n```\n'),
  _Case('divider', [_type('---dt')], '---\n\ndt\n'),
  _Case('equation', [_type(r'$$ x^2')], '\$\$\nx^2\n\$\$\n'),
  // No shortcut: text, which md-codec escapes where it would read back as a block.
  _Case('divider, undo', [_type('---'), _key('ctrl+z'), _type('dt')], '---dt\n'),
  _Case('dashes after text stay text', [_type('a---')], 'a---\n'),
  _Case(
    'two dollars and a letter stay text',
    [_type(r'$$dt')],
    r'&#36;$dt'
        '\n',
  ),
  _Case('trigger mid-line stays text', [_type('a [] dt')], 'a [] dt\n'),
  _Case('slash heading', [_type('/head'), _settle, _key('Return'), _type('dt')], '# dt\n'),
  _Case('slash to-do', [_type('/todo'), _settle, _key('Return'), _type('dt')], '- [ ] dt\n'),
  _Case('slash toggle', [
    _type('/toggle'),
    _settle,
    _key('Return'),
    _type('dt'),
  ], '<details>\n<summary>dt</summary>\n\n</details>\n'),
  _Case('slash callout', [
    _type('/callout'),
    _settle,
    _key('Return'),
    _type('dt'),
  ], '> [!INFO]\n> dt\n'),
  _Case('slash quote', [_type('/quote'), _settle, _key('Return'), _type('dt')], '> dt\n'),
  _Case('slash divider', [_type('/divider'), _settle, _key('Return'), _type('dt')], '---\n\ndt\n'),
  _Case('page link [[', [_type('[[Oth'), _settle, _key('Return'), _type(' dt')], '[[Other]] dt\n'),
  _Case('page link @', [_type('@Oth'), _settle, _key('Return'), _type(' dt')], '[[Other]] dt\n'),
  _Case('page embed ![[', [
    _type('![[Oth'),
    _settle,
    _key('Return'),
    _type('dt'),
  ], '![[Other]]\n\ndt\n'),
  _Case('slash embed', [
    _type('/embed'),
    _settle,
    _key('Return'),
    _type('Oth'),
    _settle,
    _key('Return'),
    _type('dt'),
  ], '![[Other]]\n\ndt\n'),
  _Case('to-do, Enter, more', [
    _type('[] dt'),
    _key('Return'),
    _type('ok'),
  ], '- [ ] dt\n- [ ] ok\n'),
  _Case('to-do, Enter on empty item leaves the list', [
    _type('[] dt'),
    _key('Return'),
    _key('Return'),
    _type('ok'),
  ], '- [ ] dt\n\nok\n'),
  _Case('to-do, Backspace at its start', [
    _type('[] dt'),
    _key('Home BackSpace'),
    _type('x'),
  ], 'xdt\n'),
  _Case('bullet, Backspace right after', [_type('- '), _key('BackSpace'), _type('dt')], 'dt\n'),
  _Case('Ctrl+Alt+2', [_key('ctrl+alt+2'), _type('dt')], '## dt\n'),
  _Case('Ctrl+Alt+0 after a heading', [_type('# '), _key('ctrl+alt+0'), _type('dt')], 'dt\n'),
  _Case('Ctrl+Shift+7', [_key('ctrl+shift+7'), _type('dt')], '1. dt\n'),
  _Case('Ctrl+Shift+8', [_key('ctrl+shift+8'), _type('dt')], '- dt\n'),
  _Case('Ctrl+Shift+9', [_key('ctrl+shift+9'), _type('dt')], '- [ ] dt\n'),
  _Case('Ctrl+Shift+B', [_key('ctrl+shift+b'), _type('dt')], '> dt\n'),
  _Case('Ctrl+Alt+C', [_key('ctrl+alt+c'), _type('dt')], '```\ndt\n```\n'),
  _Case('Esc, Delete', [
    _type('a'),
    _key('Return'),
    _type('b'),
    _key('Escape'),
    _key('Delete'),
    _type('dt'),
  ], 'dta\n'),
  _Case('Esc, Shift+Up, Backspace', [
    _type('a'),
    _key('Return'),
    _type('b'),
    _key('Escape'),
    _key('shift+Up'),
    _key('BackSpace'),
    _type('dt'),
  ], 'dt\n'),
  _Case('Esc, Enter', [_type('a'), _key('Escape'), _key('Return'), _type('dt')], 'adt\n'),
  _Case('slash due date', [
    _type('[] dt /due'),
    _settle,
    _key('Return'),
  ], '- [ ] dt 📅 ${DateTime.now().toIso8601String().substring(0, 10)}\n'),
  // Text typed at the end of bold text stays bold, as in the React editor.
  _Case(
    'paste after a shortcut',
    [_type('[] '), _key('ctrl+v'), _type(' dt')],
    '- [ ] **bold dt**\n',
    clipboard: '**bold**',
  ),
  if (Platform.environment['INPUT_PROBE_IME'] == '1') ...[
    _Case('pinyin', [_pinyinOn, _type('nihao'), _key('space'), _pinyinOff], '你好\n'),
    _Case('pinyin after a to-do', [
      _type('[] '),
      _pinyinOn,
      _type('nihao'),
      _key('space'),
      _pinyinOff,
      _type('dt'),
    ], '- [ ] 你好dt\n'),
    _Case('pinyin after a heading', [
      _type('# '),
      _pinyinOn,
      _type('nihao'),
      _key('space'),
      _pinyinOff,
    ], '# 你好\n'),
    _Case('pinyin, Enter in a to-do, pinyin', [
      _type('[] '),
      _pinyinOn,
      _type('nihao'),
      _key('space'),
      _key('Return'),
      _type('zhongwen'),
      _key('space'),
      _pinyinOff,
    ], '- [ ] 你好\n- [ ] 中文\n'),
  ],
];

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final env = Platform.environment;
  final display = env['INPUT_PROBE_DISPLAY'];
  final probing = env['INPUT_PROBE'] == '1' && display != null && env['DISPLAY'] == display;

  // Runs xdotool on the probe's display only, pumping frames while it types.
  Future<void> xdotool(WidgetTester tester, List<String> args) async {
    final run = Process.run('xdotool', args, environment: {'DISPLAY': display!});
    var done = false;
    final result = run.whenComplete(() => done = true);
    while (!done) {
      await tester.pump(const Duration(milliseconds: 16));
    }
    final ran = await result;
    if (ran.exitCode != 0) throw StateError('xdotool ${args.join(' ')}: ${ran.stderr}');
  }

  Future<void> settle(WidgetTester tester, Duration time) async {
    final end = DateTime.now().add(time);
    while (DateTime.now().isBefore(end)) {
      await tester.pump(const Duration(milliseconds: 16));
    }
  }

  testWidgets('real keys type Markdown shortcuts, menus and pastes', (tester) async {
    final home = throwawayHome();
    final vault = '${home.path}/CortexMD';
    File('$vault/Other.md').writeAsStringSync('Another page.\n');
    for (final (index, _) in _cases.indexed) {
      File('$vault/Case $index.md').writeAsStringSync('x\n');
    }
    final workspace = await startRealApp(tester, home);
    await xdotool(tester, [
      'search',
      '--sync',
      '--onlyvisible',
      '--class',
      appWindowClass,
      'windowfocus',
      '--sync',
    ]);
    final failed = <String>[];
    for (final (index, probe) in _cases.indexed) {
      final file = 'Case $index.md';
      await workspace.openPage(file, 'Case $index');
      await settle(tester, const Duration(milliseconds: 600));
      final editor = find
          .byType(LineRow)
          .evaluate()
          .map((row) => (row.widget as LineRow).editor)
          .firstWhere((editor) => editor.pagePath.endsWith(file));
      final first = editor.idAt(0);
      editor.setSelection(DocSelection.collapsed(DocPosition(first, 1)));
      await settle(tester, const Duration(milliseconds: 200));
      await xdotool(tester, ['key', 'BackSpace']);
      if (probe.clipboard case final text?) await Clipboard.setData(ClipboardData(text: text));
      for (final step in probe.steps) {
        switch (step.tool) {
          case 'type':
            await xdotool(tester, ['type', '--delay', '60', '--', step.arg]);
          case 'key':
            await xdotool(tester, ['key', '--delay', '60', ...step.arg.split(' ')]);
          case 'pinyin':
            await Process.run('fcitx5-remote', [step.arg]);
            await settle(tester, const Duration(milliseconds: 300));
          default:
            await settle(tester, const Duration(milliseconds: 600));
        }
        await settle(tester, const Duration(milliseconds: 150));
      }
      // The save's debounce is 800 ms.
      await settle(tester, const Duration(milliseconds: 1500));
      final saved = File('$vault/$file').readAsStringSync();
      final shown = editor.handleOf(editor.selection!.extent.line)?.controller?.text;
      final ok = saved == probe.markdown;
      if (!ok) failed.add(probe.name);
      // ignore: avoid_print
      print(
        'INPUT_CASE ${ok ? 'ok' : 'FAIL'} ${probe.name}: saved ${_quoted(saved)}'
        '${ok ? '' : ', wanted ${_quoted(probe.markdown)}'}, caret line shows ${_quoted(shown ?? '')}',
      );
    }
    // ignore: avoid_print
    print('INPUT_DONE ${_cases.length - failed.length}/${_cases.length} passed');
    expect(failed, isEmpty);
  }, skip: !probing);
}

String _quoted(String text) => '"${text.replaceAll('\n', r'\n')}"';
