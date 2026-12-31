// The Licences panel: every name in the registry in the alphabet's order, each opening its
// text, and Escape closing one panel at a time.
import 'package:cortexmd/src/ui/settings/licences.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('lists the names, and opens each one’s text', (tester) async {
    LicenseRegistry.reset();
    addTearDown(LicenseRegistry.reset);
    LicenseRegistry.addLicense(
      () => Stream.fromIterable(const [
        LicenseEntryWithLineBreaks(['zebra', 'Apple'], 'Shared words.'),
        LicenseEntryWithLineBreaks(['Apple'], 'Words of its own.'),
      ]),
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) =>
              TextButton(onPressed: () => showLicences(context), child: const Text('Open')),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    expect(
      tester.getTopLeft(find.text('Apple')).dy,
      lessThan(tester.getTopLeft(find.text('zebra')).dy),
    );

    await tester.tap(find.text('Apple'));
    await tester.pumpAndSettle();
    expect(find.text('Shared words.'), findsOneWidget);
    expect(find.text('Words of its own.'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Shared words.'), findsNothing);
    expect(find.text('Licences'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Licences'), findsNothing);
  });
}
