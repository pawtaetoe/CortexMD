// The brief's control states: a disabled control is faint with no fill, a date field has the
// Outline edge, and the colour dot is drawn filled.
import 'package:cortexmd/src/ui/kit/app_checkbox.dart';
import 'package:cortexmd/src/ui/kit/app_icon_button.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/app_select.dart';
import 'package:cortexmd/src/ui/kit/app_switch.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/kit/kit_icon.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/page/property_fields.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

Future<void> _pump(WidgetTester tester, Widget child) => tester.pumpWidget(
  MaterialApp(
    home: Scaffold(body: Center(child: child)),
  ),
);

Iterable<BoxDecoration> _boxes(WidgetTester tester, Type type) => tester
    .widgetList<Container>(find.descendant(of: find.byType(type), matching: find.byType(Container)))
    .map((box) => box.decoration)
    .whereType<BoxDecoration>();

void main() {
  final palette = Palette.light;

  testWidgets('a disabled button of any tone is faint with no fill or fading', (tester) async {
    for (final tone in ButtonTone.values) {
      await _pump(tester, LabelButton('Save', tone: tone, onPressed: null));

      expect(tester.widget<Text>(find.text('Save')).style!.color, palette.faint);
      expect(tester.widget<Pressable>(find.byType(Pressable)).fill, isNull);
      expect(find.byType(Opacity), findsNothing);
    }
  });

  testWidgets('a disabled checkbox and its words are faint with no fill', (tester) async {
    await _pump(
      tester,
      const AppCheckboxRow(value: true, onChanged: null, label: 'Sync', detail: 'Off'),
    );

    for (final words in ['Sync', 'Off']) {
      expect(tester.widget<Text>(find.text(words)).style!.color, palette.faint);
    }
    // The box is the one with an edge; the Pressable's fills have none.
    final box = _boxes(tester, AppCheckboxRow).where((box) => box.border != null).single;
    expect(box.color, isNull);
    expect((box.border! as Border).top.color, palette.faint);
  });

  testWidgets('a disabled switch has no filled track', (tester) async {
    await _pump(tester, const AppSwitch(value: true, onChanged: null, label: 'Sync'));

    final fills = [for (final box in _boxes(tester, AppSwitch)) box.color];
    // The border round the track, the empty track and the thumb.
    expect(fills.nonNulls.where((fill) => fill.a > 0), [palette.faint]);
  });

  testWidgets('a disabled icon button and select are faint', (tester) async {
    await _pump(
      tester,
      const Column(
        children: [
          AppIconButton(icon: AppIcons.history, label: 'History', onPressed: null),
          AppSelect<int>(label: 'Role', options: [], onChanged: _ignore),
        ],
      ),
    );

    expect(tester.widget<Icon>(find.byIcon(AppIcons.history)).color, palette.faint);
    expect(tester.widget<Text>(find.text('Role')).style!.color, palette.faint);
    expect(
      tester
          .widget<Pressable>(
            find.descendant(of: find.byType(AppSelect<int>), matching: find.byType(Pressable)),
          )
          .fill,
      isNull,
    );
  });

  testWidgets('a date field has the Outline edge', (tester) async {
    await _pump(
      tester,
      PickerField(kind: DateKind.date, label: 'Due', value: '', onChanged: (_) {}),
    );

    final edge = tester
        .widgetList<DecoratedBox>(find.byType(DecoratedBox))
        .map((box) => box.decoration)
        .whereType<BoxDecoration>()
        .map((box) => box.border)
        .whereType<Border>()
        .single;
    expect(edge.top.color, palette.outline);
  });

  testWidgets('the colour dot is filled, and other icons stay icons', (tester) async {
    await _pump(tester, const KitIcon(AppIcons.colourDot, size: 12, color: Color(0xFF123456)));
    expect(find.byType(Icon), findsNothing);
    final dot = _boxes(tester, KitIcon).single;
    expect((dot.shape, dot.color), (BoxShape.circle, const Color(0xFF123456)));

    await _pump(tester, const KitIcon(AppIcons.history, size: 12, color: Color(0xFF123456)));
    expect(find.byIcon(AppIcons.history), findsOneWidget);
  });
}

void _ignore(int value) {}
