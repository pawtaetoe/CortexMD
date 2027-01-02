// Where the Tasks view puts its filters and its New task button, on a computer and a phone.
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/tasks/tasks_view.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/app_fonts.dart';
import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _menus = ['Any date', 'Any page', 'Any tag'];

Finder _inTasks(Finder finder) => find.descendant(of: find.byType(TasksView), matching: finder);

Future<void> _open(WidgetTester tester, Size size) async {
  final fake = FakeBackend()..taskItems.addAll(sampleTasks());
  await pumpShell(tester, backend: fake, size: size);
  shellWorkspace(tester).openTasks();
  await tester.pumpAndSettle();
}

void main() {
  setUpAll(loadAppFonts);

  for (final width in const [1280.0, 2394.0]) {
    testDesktop('the filters end under New task, ${width.toInt()} wide', (tester) async {
      await _open(tester, Size(width, 1300));
      final button = tester.getRect(_inTasks(find.byType(LabelButton)).first);
      final strip = tester.getRect(_inTasks(find.text('List')));
      final tag = tester.getRect(_inTasks(find.text('Any tag')));
      // The menu's chevron and padding are between its words and the edge.
      expect(tag.right, inInclusiveRange(button.right - 48, button.right));
      expect(tag.center.dy, closeTo(strip.center.dy, 2));
    });
  }

  testWidgets('a phone keeps the filters on one line and New task is a +', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    try {
      await _open(tester, const Size(390, 844));
      final lines = {for (final words in _menus) tester.getCenter(_inTasks(find.text(words))).dy};
      expect(lines, hasLength(1));

      expect(_inTasks(find.text('New task')), findsNothing);
      final add = _inTasks(find.bySemanticsLabel('New task'));
      expect(tester.getSize(add).shortestSide, greaterThanOrEqualTo(48));
      await tester.tap(add);
      await tester.pumpAndSettle();
      expect(find.text('Add task'), findsOneWidget);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });
}
