// The two hands' marks: each is read out, grows with the text and keeps its contrast.
import 'package:cortexmd/src/ui/kit/hands.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/contrast.dart';

Future<void> _pump(WidgetTester tester, {double scale = 1, double size = Font.ui}) =>
    tester.pumpWidget(
      MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context).copyWith(textScaler: TextScaler.linear(scale)),
          child: child!,
        ),
        home: Material(
          child: DefaultTextStyle(
            style: TextStyle(fontSize: size),
            child: Builder(
              builder: (context) => Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  const AgentMark(),
                  const PersonMark(name: 'mira', label: 'You'),
                  CustomPaint(
                    key: const Key('rail'),
                    size: const Size(100, 60),
                    painter: AgentRailPainter(Palette.of(context), em: handEm(context)),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );

Color _fill(WidgetTester tester, Type mark) {
  final box = find.descendant(of: find.byType(mark), matching: find.byType(DecoratedBox));
  return (tester.widget<DecoratedBox>(box).decoration as BoxDecoration).color!;
}

Color _glyph(WidgetTester tester, String glyph) =>
    tester.widget<Text>(find.text(glyph)).style!.color!;

void main() {
  testWidgets('each mark and the rail are read out', (tester) async {
    final semantics = tester.ensureSemantics();
    await _pump(tester);

    expect(find.bySemanticsLabel('You'), findsOneWidget);
    expect(find.text('M'), findsOneWidget);
    // The mark's and the rail's.
    expect(find.semantics.byLabel('Your agent'), findsExactly(2));
    semantics.dispose();
  });

  testWidgets('marks and rail grow with the text', (tester) async {
    await _pump(tester);
    final agent = tester.getSize(find.byType(AgentMark));
    expect(agent, const Size.square(Font.ui * 1.5));
    expect(tester.getSize(find.byType(PersonMark)), agent);

    await _pump(tester, scale: 2);
    expect(tester.getSize(find.byType(AgentMark)), agent * 2);
    expect(tester.getSize(find.byType(PersonMark)), agent * 2);
    final rail = tester.widget<CustomPaint>(find.byKey(const Key('rail'))).painter;
    expect((rail! as AgentRailPainter).em, Font.ui * 2);

    await _pump(tester, size: Font.ui * 2);
    expect(tester.getSize(find.byType(AgentMark)), agent * 2);
  });

  for (final brightness in Brightness.values) {
    testWidgets('marks keep their contrast in ${brightness.name}', (tester) async {
      tester.platformDispatcher.platformBrightnessTestValue = brightness;
      addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
      await _pump(tester);
      final palette = brightness == Brightness.dark ? Palette.dark : Palette.light;

      expect(contrast(_glyph(tester, 'a'), _fill(tester, AgentMark)), greaterThanOrEqualTo(4.5));
      expect(contrast(_glyph(tester, 'M'), _fill(tester, PersonMark)), greaterThanOrEqualTo(4.5));
      expect(contrast(_fill(tester, PersonMark), palette.page), greaterThanOrEqualTo(3));
      // The dashed edge and the rail.
      expect(contrast(palette.agent, palette.page), greaterThanOrEqualTo(3));
      expect(find.byKey(const Key('rail')), paints..path(color: palette.agent));
    });
  }

  test('the agent’s text styles are mono Blueprint and dotted', () {
    for (final palette in [Palette.light, Palette.dark]) {
      expect(palette.agentWords().fontFamily, Font.mono);
      expect(palette.agentWords().color, palette.agent);
      expect(palette.agentUnderline.decorationStyle, TextDecorationStyle.dotted);
      expect(palette.agentUnderline.decorationColor, palette.agent);
    }
  });
}
