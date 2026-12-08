// For a real input method driven from outside (tool/ime-probe.sh): opens a page in a
// throwaway home, puts the caret at the end of its first line, prints IME_READY, then for
// 20 seconds each change of that line as shown (composing included) and committed, and
// of the line after it (where Enter goes).
// Skips unless IME_PROBE=1.
import 'dart:convert';
import 'dart:io';

import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import 'support/real_app.dart';

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;

  testWidgets('a real input method types into the editor', (tester) async {
    final home = throwawayHome();
    File('${home.path}/CortexMD/Probe.md').writeAsStringSync('Typed: \n\nThe line below.\n');
    final workspace = await startRealApp(tester, home);
    await workspace.openPage('Probe.md', 'Probe');
    await tester.pump(const Duration(milliseconds: 500));
    final editor = tester.widget<LineRow>(find.byType(LineRow).first).editor;
    final id = editor.idAt(0);
    editor.setSelection(DocSelection.collapsed(DocPosition(id, editor.lineAt(0).length)));
    await tester.pump(const Duration(milliseconds: 500));

    // ignore: avoid_print
    print('IME_READY');
    String state() => jsonEncode({
      'shown': editor.handleOf(id)!.controller!.text,
      'committed': editor.lineAt(0).text,
      'next': editor.lineAt(1).text,
    });
    var last = state();
    final end = DateTime.now().add(const Duration(seconds: 20));
    while (DateTime.now().isBefore(end)) {
      await tester.pump(const Duration(milliseconds: 50));
      final now = state();
      if (now != last) {
        // ignore: avoid_print
        print('IME_STEP $now');
        last = now;
      }
    }
    // ignore: avoid_print
    print('IME_DONE $last');
  }, skip: Platform.environment['IME_PROBE'] != '1');
}
