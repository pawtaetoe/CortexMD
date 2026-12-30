// The bundled fonts' licences, for Flutter's licence registry.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

const _licences = {
  'Atkinson Hyperlegible Next': 'fonts/AtkinsonHyperlegibleNext-OFL.txt',
  'Atkinson Hyperlegible Mono': 'fonts/AtkinsonHyperlegibleMono-OFL.txt',
  'Inter': 'fonts/Inter-LICENSE.txt',
};

void registerFontLicences() => LicenseRegistry.addLicense(() async* {
  for (final MapEntry(key: family, value: asset) in _licences.entries) {
    yield LicenseEntryWithLineBreaks([family], await rootBundle.loadString(asset));
  }
});
