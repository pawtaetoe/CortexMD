// Ways into the pages of Settings, as the user goes there.
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:flutter_test/flutter_test.dart';

import 'shell_harness.dart';

Finder inSettings(Finder target) =>
    find.descendant(of: find.byType(SettingsView), matching: target);

// Opens Settings if it isn't yet, presses `page` in its list, then `then` on that page.
Future<void> openSettingsPage(WidgetTester tester, String page, {String? then}) async {
  if (find.byType(SettingsView).evaluate().isEmpty) {
    shellWorkspace(tester).openSettings();
    await tester.pumpAndSettle();
  }
  await _press(tester, inSettings(find.text(page)).first);
  if (then != null) await _press(tester, inSettings(find.text(then)).last);
}

Future<void> _press(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.pumpAndSettle();
  await tester.tap(target);
  await tester.pumpAndSettle();
}
