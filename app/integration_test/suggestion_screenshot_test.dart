// Screenshots of an agent's suggestions in SHOT_DIR, light then dark, at 100% and 200% text,
// over the test fakes: suggestion-<size>-<text>-<theme>.png (drawn in the page, beside a
// person's comment), suggestion-panel-<size>-<text>-<theme>.png (with its thread open) and
// suggestion-person-<size>-<text>-<theme>.png (with the person's thread open), on a desktop and
// a 390×844 phone. Skips when SHOT_DIR is unset (README). Run it in debug: the phone's look
// needs a platform override, which only a debug build takes.
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import '../test/support/fake_backend.dart';
import '../test/support/tiptap.dart';

const _settle = Duration(milliseconds: 600);
const _page = 'Garden plan.md';

Future<void> _shoot(GlobalKey boundary, String path, double ratio) async {
  final render = boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  final image = await render.toImage(pixelRatio: ratio);
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  File(path).writeAsBytesSync(png!.buffer.asUint8List());
}

Map<String, Object?> _in(String thread, String value) => {
  ...text(value),
  'marks': [
    {
      'type': 'reviewHighlight',
      'attrs': {'commentId': thread},
    },
  ],
};

ReviewThread _thread(String id, String on, String writer, String words, [String? change]) =>
    ReviewThread(
      id: id,
      title: '“$on”',
      change: change == null ? null : ProposedChange(old: on, new_: change),
      comments: [ThreadComment(id: '$id-1', writer: writer, text: words)],
      onPage: true,
    );

FakeBackend _backend() {
  const code = 'run `just water` every morning';
  final backend = FakeBackend(paired: true)
    ..pages['local']![_page] = 'Garden plan'
    ..bodies[_page] = jsonEncode(
      doc([
        node('heading', [text('Beds '), _in('c1', 'for spring')], {'level': 1}),
        p('What goes in, and when.'),
        node('paragraph', [
          text('Plant the runner beans '),
          _in('c2', 'after the last frost'),
          text(', beside the fence where the sun stays longest and the wind is broken.'),
        ]),
        node('paragraph', [text('Then '), _in('c3', 'water by hand'), text('.')]),
        node('paragraph', [
          text('Order the seeds'),
          _in('c4', ' as soon as possible'),
          text(' before March.'),
        ]),
        node('paragraph', [text('Ask Bea about '), _in('c5', 'the shed'), text('.')]),
      ]),
    )
    ..docs[code] = doc([
      node('paragraph', [
        text('run '),
        text('just water', ['code']),
        text(' every morning'),
      ]),
    ])
    ..reviews[_page] = 'review';
  backend.threads['review'] = [
    _thread('c1', 'for spring', 'Agent', 'The plan runs to June.', 'for spring and early summer'),
    _thread(
      'c2',
      'after the last frost',
      'Agent',
      'The frost date moves from year to year.',
      'in the second week of May, once the nights stay above eight degrees',
    ),
    _thread('c3', 'water by hand', 'Agent', 'There is a recipe for it.', code),
    _thread('c4', ' as soon as possible', 'Agent', 'March already says when.', ''),
    _thread('c5', 'the shed', 'Bea', 'Which one?'),
  ];
  return backend;
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final out = Platform.environment['SHOT_DIR'];

  for (final (name, size, ratio, platform) in [
    ('desktop', const Size(1440, 900), 1.0, TargetPlatform.linux),
    ('phone', const Size(390, 844), 2.0, TargetPlatform.android),
  ]) {
    testWidgets('screenshots of suggestions on a $name', (tester) async {
      debugDefaultTargetPlatformOverride = platform;
      tester.view
        ..physicalSize = size * ratio
        ..devicePixelRatio = ratio;
      addTearDown(tester.view.reset);
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final boundary = GlobalKey();
      await tester.pumpWidget(
        RepaintBoundary(
          key: boundary,
          child: CortexMdApp(start: () async => _backend()),
        ),
      );
      await tester.pump(_settle);
      final workspace = tester.widget<Shell>(find.byType(Shell)).workspace;
      await workspace.refreshTrees();
      await workspace.openPage(_page, 'Garden plan');
      await tester.pump(_settle);
      final EditorController editor = tester.widget<LineRow>(find.byType(LineRow).first).editor;

      for (final scale in [1.0, 2.0]) {
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
          workspace.appearance.setTheme(theme);
          final shot = '$name-${(scale * 100).round()}-${theme.name}';
          // The heading's block handle and fold caret stand beside its rail.
          editor.hoveredLine.value = editor.idAt(0);
          await tester.pump(_settle);
          await _shoot(boundary, '$out/suggestion-$shot.png', ratio);
          editor.review!.show(focus: 'c2');
          await tester.pump(_settle);
          await _shoot(boundary, '$out/suggestion-panel-$shot.png', ratio);
          editor.review!.close();
          await tester.pump(_settle);
          editor.review!.show(focus: 'c5');
          await tester.pump(_settle);
          await _shoot(boundary, '$out/suggestion-person-$shot.png', ratio);
          editor.review!.close();
          await tester.pump(_settle);
        }
      }
      debugDefaultTargetPlatformOverride = null;
    }, skip: out == null);
  }
}
