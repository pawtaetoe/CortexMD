// AppSelect: the chosen option and a chevron; its options open as a menu (a sheet on a phone),
// the chosen one ticked; a tap or the keyboard picks, Escape closes and the focus goes back.
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/app_select.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/picker_harness.dart';

const _options = [
  AppSelectOption('active', 'Active', icon: Icons.play_arrow),
  AppSelectOption('backlog', 'Backlog'),
  AppSelectOption('done', 'Done'),
];

Future<List<String>> _pump(
  WidgetTester tester, {
  String? value = 'backlog',
  String? placeholder,
  bool quiet = false,
}) async {
  final picked = <String>[];
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 240,
            child: AppSelect<String>(
              label: 'Status',
              value: value,
              placeholder: placeholder,
              quiet: quiet,
              options: _options,
              onChanged: picked.add,
            ),
          ),
        ),
      ),
    ),
  );
  return picked;
}

void main() {
  testWidgets('shows the chosen option with a chevron, else its placeholder', (tester) async {
    await _pump(tester);
    expect(find.text('Backlog'), findsOneWidget);
    expect(find.byIcon(AppIcons.dropdown), findsOneWidget);

    await _pump(tester, value: null, placeholder: 'Choose a status');
    expect(find.text('Choose a status'), findsOneWidget);
    expect(find.text('Backlog'), findsNothing);
  });

  testWidgets('a tap opens the menu with the chosen option ticked, and a tap picks and closes', (
    tester,
  ) async {
    final picked = await _pump(tester);
    await tester.tap(find.text('Backlog'));
    await tester.pumpAndSettle();

    expect(find.text('Active'), findsOneWidget);
    expect(find.text('Done'), findsOneWidget);
    final ticked = find.ancestor(of: find.byIcon(AppIcons.chosen), matching: find.byType(Row));
    expect(find.descendant(of: ticked.first, matching: find.text('Backlog')), findsOneWidget);
    expect(find.byIcon(AppIcons.chosen), findsOneWidget);

    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    expect(picked, ['done']);
    expect(find.text('Active'), findsNothing);
  });

  testWidgets('the chevron turns over while the menu is open and back after', (tester) async {
    await _pump(tester);
    double turns() => tester
        .widget<RotationTransition>(
          find.descendant(
            of: find.byType(AppSelect<String>),
            matching: find.byType(RotationTransition),
          ),
        )
        .turns
        .value;
    expect(turns(), 0);

    await tester.tap(find.text('Backlog'));
    await tester.pumpAndSettle();
    expect(turns(), closeTo(0.5, 0.001));

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(turns(), 0);
  });

  testWidgets('Down opens it from the keyboard, Down and Enter pick, the focus comes back', (
    tester,
  ) async {
    final picked = await _pump(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    final trigger = FocusManager.instance.primaryFocus!;

    await press(tester, LogicalKeyboardKey.arrowDown);
    expect(find.text('Active'), findsOneWidget);
    // The menu's first entry has the focus; one Down on, it is Backlog, and one more Done.
    await press(tester, LogicalKeyboardKey.arrowDown);
    await press(tester, LogicalKeyboardKey.arrowDown);
    await press(tester, LogicalKeyboardKey.enter);

    expect(picked, ['done']);
    expect(find.text('Active'), findsNothing);
    expect(trigger.hasFocus, isTrue);
  });

  testWidgets('Enter opens it and Escape closes it without a pick, the focus coming back', (
    tester,
  ) async {
    final picked = await _pump(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    final trigger = FocusManager.instance.primaryFocus!;

    await press(tester, LogicalKeyboardKey.enter);
    expect(find.text('Active'), findsOneWidget);
    await press(tester, LogicalKeyboardKey.escape);

    expect(find.text('Active'), findsNothing);
    expect(picked, isEmpty);
    expect(trigger.hasFocus, isTrue);
  });

  testWidgets('a quiet one is a faint inline button, and says its label when none is chosen', (
    tester,
  ) async {
    await _pump(tester, value: null, quiet: true);
    expect(find.text('Status'), findsOneWidget);
    // No bordered field around it.
    expect(
      find.ancestor(of: find.byType(AppSelect<String>), matching: find.byType(DecoratedBox)),
      findsNothing,
    );
  });

  testWidgets('it is a button named for screen readers, with its choice, and says it can expand', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await _pump(tester);
    expect(find.bySemanticsLabel('Status: Backlog'), findsOneWidget);
    expect(
      tester.getSemantics(find.bySemanticsLabel('Status: Backlog')),
      isSemantics(
        label: 'Status: Backlog',
        isButton: true,
        hasExpandedState: true,
        isExpanded: false,
      ),
    );
    semantics.dispose();
  });

  testWidgets('on a phone it opens as a sheet of finger-sized rows', (tester) async {
    await onPhone(tester, () async {
      final picked = await _pump(tester);
      final field = tester.getSize(find.byType(AppSelect<String>));
      expect(field.height, greaterThanOrEqualTo(48));

      await tester.tap(find.text('Backlog'));
      await tester.pumpAndSettle();
      expect(find.byType(BottomSheet), findsOneWidget);
      final row = find.ancestor(of: find.text('Done'), matching: find.byType(ConstrainedBox));
      expect(tester.getSize(row.first).height, greaterThanOrEqualTo(48));

      await tester.tap(find.text('Done'));
      await tester.pumpAndSettle();
      expect(picked, ['done']);
      expect(find.byType(BottomSheet), findsNothing);
    });
  });
}
