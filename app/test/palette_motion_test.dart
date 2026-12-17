// The command palette under reduced motion: an even fade that is whole within
// `Motion.overlay`, with nothing growing or sliding.
import 'package:cortexmd/src/state/palette_state.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/kit/motion.dart';
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';

void main() {
  testWidgets('under reduced motion it is fully shown within Motion.overlay', (tester) async {
    final palette = PaletteState(
      FakeBackend(),
      commands: () => const [],
      recents: () => const [],
      placeOf: (_) => '',
    );
    await tester.pumpWidget(
      MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context).copyWith(disableAnimations: true),
          child: child!,
        ),
        home: Scaffold(
          body: PaletteLayer(palette: palette, onOpen: (_, _, [_ = OpenIn.here]) {}),
        ),
      ),
    );

    palette.show();
    await tester.pump();
    final shown = tester.widget<CommandPalette>(find.byType(CommandPalette)).shown;
    await tester.pump(Motion.overlay ~/ 2);
    // Even: halfway through the time, about halfway shown.
    expect(shown.value, moreOrLessEquals(0.5, epsilon: 0.1));

    await tester.pump(Motion.overlay ~/ 2);
    expect(shown.value, 1);
    final card = find.descendant(of: find.byType(PopIn), matching: find.byType(Opacity));
    expect(tester.widget<Opacity>(card.first).opacity, 1);
    // Nothing grows or slides.
    expect(find.descendant(of: find.byType(PopIn), matching: find.byType(Transform)), findsNothing);
  });
}
