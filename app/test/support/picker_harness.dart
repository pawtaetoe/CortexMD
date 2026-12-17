// A window with one button that opens a kit picker, for the kit's popover and sheet tests.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

// Shows `open` from a button named Open, and returns the button's focus node.
Future<FocusNode> pumpOpener(WidgetTester tester, Future<void> Function(BuildContext) open) async {
  final trigger = FocusNode(debugLabel: 'Open');
  addTearDown(trigger.dispose);
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Align(
          alignment: Alignment.topLeft,
          child: Builder(
            builder: (context) => TextButton(
              focusNode: trigger,
              onPressed: () => open(context),
              child: const Text('Open'),
            ),
          ),
        ),
      ),
    ),
  );
  return trigger;
}

// Taps Open and waits for the picker to settle.
Future<void> tapOpen(WidgetTester tester) async {
  await tester.tap(find.text('Open'));
  await tester.pumpAndSettle();
}

Future<void> press(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await tester.pumpAndSettle();
}

// Runs `body` on a 390 x 844 Android phone, then puts the platform back.
Future<void> onPhone(WidgetTester tester, Future<void> Function() body) async {
  debugDefaultTargetPlatformOverride = TargetPlatform.android;
  tester.view
    ..physicalSize = const Size(390, 844)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  try {
    await body();
  } finally {
    debugDefaultTargetPlatformOverride = null;
  }
}
