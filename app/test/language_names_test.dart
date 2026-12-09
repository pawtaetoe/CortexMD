// Dictionary names in words for Settings → Spelling.
import 'package:cortexmd/src/ui/settings/language_names.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final (dictionary, name) in [
    ('en_US', 'English (US)'),
    ('en_GB', 'English (UK)'),
    ('de_CH', 'German (Switzerland)'),
    ('pt-BR', 'Portuguese (Brazil)'),
    ('fr', 'French'),
    ('de_DE_frami', 'German (Germany, frami)'),
    ('en_ZZ', 'English (ZZ)'),
    ('xx_YY', 'xx-YY'),
  ]) {
    test('$dictionary reads as $name', () => expect(languageName(dictionary), name));
  }
}
