// Settings' shared rows: a phone stacks a setting's control under its words and lets the
// explanation run in full, a field asks for the keyboard and autofill it is given, and screen
// readers hear each field and lone switch once, by its name.
import 'package:cortexmd/src/ui/kit/app_switch.dart';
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

  testWidgets('a row too narrow for both, or with large text, stacks on a computer too', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.linux;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    try {
      for (final (width, scale, stacked) in const [
        (536.0, 1.0, false),
        (530.0, 1.0, true),
        (900.0, 2.0, true),
        (1040.0, 2.0, false),
      ]) {
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        await _pump(
          tester,
          const SettingsRow(label: 'Theme', detail: 'Light or dark.', child: Text('Control')),
          size: Size(width, 600),
        );

        final left = tester.getTopLeft(find.text('Theme')).dx;
        expect(
          tester.getTopLeft(find.text('Control')).dx,
          stacked ? left : greaterThan(tester.getTopRight(find.text('Light or dark.')).dx),
          reason: '$width at ${scale}x',
        );
      }
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets('a lone switch stays beside its words in a narrow row on a computer', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.linux;
    try {
      await _pump(
        tester,
        SettingsRow(
          label: 'Delete branch',
          child: AppSwitch(value: false, label: 'Delete branch', onChanged: (_) {}),
        ),
        size: const Size(400, 600),
      );

      expect(
        tester.getTopLeft(find.byType(AppSwitch)).dx,
        greaterThan(tester.getTopRight(find.text('Delete branch')).dx),
      );
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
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

  testWidgets('a field is a text field named by its label, read once', (tester) async {
    final semantics = tester.ensureSemantics();
    final controller = TextEditingController();
    addTearDown(controller.dispose);
    await _pump(
      tester,
      SettingsField(controller: controller, label: 'Email'),
      size: const Size(1440, 900),
    );

    expect(
      tester.getSemantics(find.byType(TextField)),
      isSemantics(label: 'Email', isTextField: true),
    );
    // The visible name above it isn't a second node.
    expect(find.bySemanticsLabel('Email'), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('a switch in a row is read out with the row’s name', (tester) async {
    final semantics = tester.ensureSemantics();
    await _pump(
      tester,
      SettingsRow(
        label: 'Check spelling',
        detail: 'Underlines misspelled words.',
        child: AppSwitch(value: true, onChanged: (_) {}),
      ),
      size: const Size(1440, 900),
    );

    expect(
      tester.getSemantics(find.byType(AppSwitch)),
      isSemantics(
        label: 'Check spelling\nUnderlines misspelled words.',
        hasToggledState: true,
        isToggled: true,
      ),
    );
    semantics.dispose();
  });

  testWidgets('a row of several controls keeps a node for each', (tester) async {
    final semantics = tester.ensureSemantics();
    await _pump(
      tester,
      SettingsRow(
        label: 'Person',
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            TextButton(onPressed: () {}, child: const Text('Edit')),
            TextButton(onPressed: () {}, child: const Text('Remove')),
          ],
        ),
      ),
      size: const Size(1440, 900),
    );

    expect(tester.getSemantics(find.text('Edit')), isNot(isSemantics(label: 'Person')));
    expect(find.bySemanticsLabel('Remove'), findsOneWidget);
    semantics.dispose();
  });
}
