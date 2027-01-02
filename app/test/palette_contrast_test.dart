// The brief's checked contrast (docs/design.md, Colour): every colour on every surface it
// can sit on, text at 4.5:1 and marks at 3:1, light and dark.
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/contrast.dart';

const _text = 4.5;
const _mark = 3.0;

void main() {
  for (final (name, p) in [('light', Palette.light), ('dark', Palette.dark)]) {
    test('$name palette keeps the brief’s contrast', () {
      final surfaces = {
        'paper': p.page,
        'graphite': p.sidebar,
        'raised': p.raised,
        'hover': p.hover,
        'selected': p.selected,
        'lifted': p.lifted,
        'code': p.codeFill,
        'wash': p.agentWash,
      };
      const plain = ['paper', 'graphite', 'raised'];
      const filled = [...plain, 'hover', 'selected', 'lifted', 'code'];
      final pairs = <(String, Color, List<String>, double)>[
        ('ink', p.text, [...filled, 'wash'], _text),
        ('pencil', p.muted, [...filled, 'wash'], _text),
        ('faint', p.faint, filled, _text),
        ('blueprint', p.agent, [...filled, 'wash'], _text),
        ('danger', p.error, [...filled, 'wash'], _text),
        ('warn', p.warn, [...plain, 'hover', 'selected'], _text),
        ('ok', p.ok, [...plain, 'hover', 'selected'], _text),
        ('outline', p.outline, filled, _mark),
      ];
      for (final (ink, colour, fills, need) in pairs) {
        for (final fill in fills) {
          expect(
            contrast(colour, surfaces[fill]!),
            greaterThanOrEqualTo(need),
            reason: '$ink on $fill',
          );
        }
      }
      expect(contrast(p.onAccent, p.text), greaterThanOrEqualTo(_text), reason: 'on ink, ink');
      expect(contrast(p.onAccent, p.error), greaterThanOrEqualTo(_text), reason: 'on ink, danger');
    });

    test('$name calendar swatches show on the page and sidebar and carry ink', () {
      for (final swatch in [...CalendarColours.names, CalendarColours.stone]) {
        final (:bar, :tint) = p.calendarTone(swatch);
        expect(contrast(bar, p.page), greaterThanOrEqualTo(_mark), reason: '$swatch bar');
        expect(contrast(bar, p.sidebar), greaterThanOrEqualTo(_mark), reason: '$swatch on sidebar');
        expect(
          contrast(p.text, Color.alphaBlend(tint, p.page)),
          greaterThanOrEqualTo(_text),
          reason: 'ink on $swatch',
        );
      }
    });
  }
}
