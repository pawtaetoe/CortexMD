// Settings' shared rows: a phone stacks a setting's control under its words and lets the
// explanation run in full, and a field asks for the keyboard and autofill it is given.
import 'package:cortexmd/src/ui/settings/settings_parts.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

Future<void> _pump(WidgetTester tester, Widget child, {required Size size}) async {
  tester.view
    ..physicalSize = size
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Padding(padding: const EdgeInsets.all(16), child: child),
      ),
    ),
  );
}

void main() {
  testWidgets('on a phone the control sits under its label, and the explanation runs in full', (
    tester,
  ) async {
    const detail =
        'System follows your computer’s light or dark setting, and changes with the time of day '
        'on this device as well as the system’s own choice.';
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    try {
      await _pump(
        tester,
        const SettingsRow(label: 'Theme', detail: detail, child: Text('Control')),
        size: const Size(390, 844),
      );

      expect(tester.widget<Text>(find.text(detail)).maxLines, isNull);
      expect(
        tester.getTopLeft(find.text('Control')).dy,
        greaterThan(tester.getBottomLeft(find.text(detail)).dy),
      );
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('on a computer the control sits beside its label', (tester) async {
    await _pump(
      tester,
      const SettingsRow(label: 'Theme', detail: 'Light or dark.', child: Text('Control')),
      size: const Size(1440, 900),
    );

    expect(
      tester.getTopLeft(find.text('Control')).dx,
      greaterThan(tester.getTopRight(find.text('Theme')).dx),
    );
  });

  testWidgets('a field asks for the keyboard and autofill it is given', (tester) async {
    final controller = TextEditingController();
    addTearDown(controller.dispose);
    await _pump(
      tester,
      SettingsField(
        controller: controller,
        label: 'Email',
        keyboardType: TextInputType.emailAddress,
        autofillHints: const [AutofillHints.email],
      ),
      size: const Size(390, 844),
    );

    final field = tester.widget<TextField>(find.byType(TextField));
    expect(field.keyboardType, TextInputType.emailAddress);
    expect(field.autofillHints, [AutofillHints.email]);
  });
}
