// Pumps the whole app over a FakeBackend at a desktop window size, and counts widget
// builds by type through Flutter's debug rebuild hook.
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fake_backend.dart';

Future<FakeBackend> pumpShell(WidgetTester tester, {FakeBackend? backend}) async {
  final fake = backend ?? FakeBackend();
  tester.view
    ..physicalSize = const Size(1440, 900)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(CortexMdApp(start: () async => fake));
  await tester.pumpAndSettle();
  return fake;
}

// The workspace the pumped shell shows.
Workspace shellWorkspace(WidgetTester tester) => tester.widget<Shell>(find.byType(Shell)).workspace;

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
