// The fields in the editor's panels: each takes the theme's edge and focus ring, and keeps its
// name for screen readers once there is text in it.
import 'package:cortexmd/src/editor/widgets/panel_editors.dart';
import 'package:cortexmd/src/ui/kit/field_border.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/editor_harness.dart';
import 'support/tiptap.dart';

void main() {
  testWidgets('a callout\'s title field has the theme\'s edge and ring, and a name', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await openPage(
      tester,
      doc([
        node('callout', [p('q')], {'kind': 'INFO', 'title': 'Heads up'}),
      ]),
    );
    await tester.tap(find.text('Heads up'));
    await tester.pumpAndSettle();

    final field = find.descendant(of: find.byType(CalloutEditor), matching: find.byType(TextField));
    final decoration = tester
        .widget<InputDecorator>(find.descendant(of: field, matching: find.byType(InputDecorator)))
        .decoration;
    expect(decoration.filled, isNot(true));
    final border = decoration.border! as WidgetStateInputBorder;
    final rest = border.resolve({}) as FieldBorder;
    expect((rest.borderSide.color, rest.ring), (Palette.light.outline, null));
    final focused = border.resolve({WidgetState.focused}) as FieldBorder;
    expect(focused.ring, Palette.light.focus);
    expect(find.bySemanticsLabel(RegExp('Callout title')), findsOneWidget);
    semantics.dispose();
  });
}
