// Opening a page in the editor and driving it, for the editor's widget tests.
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fake_backend.dart';
import 'shell_harness.dart';

const editorPage = 'Journal.md';

// Opens Journal with `body` and returns its editor.
Future<(EditorController, FakeBackend)> openPage(
  WidgetTester tester,
  Map<String, Object?> body, {
  FakeBackend? backend,
}) async {
  final opened = await pumpShell(
    tester,
    backend: (backend ?? FakeBackend())..bodies[editorPage] = jsonEncode(body),
  );
  await tester.tap(find.text('Journal'));
  await tester.pumpAndSettle();
  return (tester.widget<LineRow>(find.byType(LineRow).first).editor, opened);
}

Map<String, Object?> bodyOf(EditorController editor) =>
    (jsonDecode(editor.toJsonString()) as Map).cast<String, Object?>();

Future<void> caret(WidgetTester tester, EditorController editor, int index, int offset) async {
  editor.setSelection(DocSelection.collapsed(DocPosition(editor.idAt(index), offset)));
  await tester.pump();
}

Future<void> press(
  WidgetTester tester,
  LogicalKeyboardKey key, {
  bool shift = false,
  bool control = false,
  bool alt = false,
}) async {
  if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
  if (control) await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  if (alt) await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
  await tester.sendKeyEvent(key);
  if (alt) await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
  if (control) await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
  await tester.pump();
}

// What the input method or keyboard leaves in the focused line.
Future<void> typeInto(WidgetTester tester, String text, int caret) async {
  tester.testTextInput.updateEditingValue(
    TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: caret),
    ),
  );
  await tester.pump();
}

// Types `keys` one character at a time as a desktop input method does, and returns the
// text the platform holds after. The platform keeps its own editing state: what it last
// sent, unless the framework sent it a newer one. So a change the framework never sent
// shows as stale text on the next key. The framework speaks last before the first key
// (the caret was placed or moved).
Future<String> typeAsPlatform(WidgetTester tester, String keys) async {
  final input = tester.testTextInput;
  TextEditingValue fromFramework() {
    final state = input.editingState!;
    return TextEditingValue(
      text: state['text']! as String,
      selection: TextSelection(
        baseOffset: state['selectionBase']! as int,
        extentOffset: state['selectionExtent']! as int,
      ),
    );
  }

  var platform = fromFramework();
  for (final key in keys.split('')) {
    final heard = input.log.length;
    final selection = platform.selection;
    platform = TextEditingValue(
      text: platform.text.replaceRange(selection.start, selection.end, key),
      selection: TextSelection.collapsed(offset: selection.start + key.length),
    );
    input.updateEditingValue(platform);
    await tester.pump();
    if (input.log.skip(heard).any((call) => call.method == 'TextInput.setEditingState')) {
      platform = fromFramework();
    }
  }
  return platform.text;
}

TextSelection sliceOf(EditorController editor, int index) =>
    editor.handleOf(editor.idAt(index))!.controller!.selection;

// A clipboard in memory, in place of the platform's.
class FakeClipboard {
  FakeClipboard(WidgetTester tester) {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (
      call,
    ) async {
      switch (call.method) {
        case 'Clipboard.setData':
          text = (call.arguments as Map)['text'] as String?;
        case 'Clipboard.getData':
          // As the platform answers when the clipboard holds no text.
          return text == null ? null : {'text': text};
      }
      return null;
    });
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
  }

  String? text;
}
