// Pumps the whole app over a FakeBackend at a desktop window size (or a phone's), and counts
// widget builds by type through Flutter's debug rebuild hook.
import 'package:cortexmd/src/core/backend.dart';
import 'package:cortexmd/src/state/updates.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fake_backend.dart';

Future<FakeBackend> pumpShell(
  WidgetTester tester, {
  FakeBackend? backend,
  Size size = const Size(1440, 900),
  UpdateController Function(Backend backend)? updates,
}) async {
  final fake = backend ?? FakeBackend();
  tester.view
    ..physicalSize = size
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(CortexMdApp(start: () async => fake, updates: updates));
  await tester.pumpAndSettle();
  return fake;
}

// A test of a mouse's behaviour: tests run as Android, which is touch at any width.
void testDesktop(String name, WidgetTesterCallback body) =>
    testWidgets(name, body, variant: TargetPlatformVariant.only(TargetPlatform.linux));

// The workspace the pumped shell shows.
Workspace shellWorkspace(WidgetTester tester) => tester.widget<Shell>(find.byType(Shell)).workspace;

// Answers the question asked before typed words are lost with Discard. Not settled, as a save
// under it may still spin.
Future<void> discardTyped(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(seconds: 1));
  expect(find.text('Discard what you typed?'), findsOneWidget);
  await tester.tap(find.text('Discard'));
}

// Builds per widget type while counting.
class BuildCounts {
  final _counts = <Type, int>{};

  void start() {
    _counts.clear();
    debugOnRebuildDirtyWidget = (element, _) {
      final type = element.widget.runtimeType;
      _counts[type] = (_counts[type] ?? 0) + 1;
    };
    addTearDown(stop);
  }

  void stop() => debugOnRebuildDirtyWidget = null;

  int of(Type type) => _counts[type] ?? 0;
}
