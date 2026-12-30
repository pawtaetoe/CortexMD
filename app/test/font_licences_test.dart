import 'package:cortexmd/src/ui/kit/font_licences.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('each bundled font has its licence', (tester) async {
    registerFontLicences();
    final licensed = await tester.runAsync(
      () => LicenseRegistry.licenses
          .where((entry) => entry.paragraphs.any((each) => each.text.contains('Open Font License')))
          .expand((entry) => entry.packages)
          .toList(),
    );

    expect(licensed, ['Atkinson Hyperlegible Next', 'Atkinson Hyperlegible Mono', 'Inter']);
  });
}
