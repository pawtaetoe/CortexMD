import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/font_licences.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('each bundled font has its licence', (tester) async {
    registerFontLicences();
    Future<List<String>?> licensed(String words) => tester.runAsync(
      () => LicenseRegistry.licenses
          .where((entry) => entry.paragraphs.any((each) => each.text.contains(words)))
          .expand((entry) => entry.packages)
          .toList(),
    );

    expect(await licensed('Open Font License'), [
      'Atkinson Hyperlegible Next',
      'Atkinson Hyperlegible Mono',
      'Inter',
    ]);
    expect(await licensed('Permission is hereby granted'), contains(AppIcons.family));
  });
}
