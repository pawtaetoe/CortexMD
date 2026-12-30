// Menus from the keyboard and at large text: Up and Down move through the entries that are
// on and wrap round, Home and End jump, Escape closes and the focus goes back to the button
// that opened it; a disabled entry says so; a long label isn't cut at double text size; on a
// phone the menu rises as a sheet.
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

// Wider than 220 px at double size, narrower than the test window.
const _longLabel = 'Move to another space';

Future<FocusNode> _pump(
  WidgetTester tester, {
  List<MenuItem?>? entries,
  List<String>? ran,
  double textScale = 1,
}) async {
  final trigger = FocusNode(debugLabel: 'Open');
  addTearDown(trigger.dispose);
  await tester.pumpWidget(
    MaterialApp(
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(textScaler: TextScaler.linear(textScale)),
        child: child!,
      ),
      home: Scaffold(
        body: Center(
          child: Builder(
            builder: (context) => TextButton(
              focusNode: trigger,
              onPressed: () => showMenuFrom(
                context,
                entries ??
                    [
                      MenuEntry('Rename', () => ran?.add('Rename')),
                      MenuEntry('Duplicate', () => ran?.add('Duplicate')),
                      null,
                      MenuEntry('Locked', () {}, enabled: false),
                      MenuEntry('Delete', () => ran?.add('Delete'), destructive: true),
                    ],
              ),
              child: const Text('Open'),
            ),
          ),
        ),
      ),
    ),
  );
  return trigger;
}

// Opens the menu from its button by the keyboard, as a keyboard user would.
Future<void> _open(WidgetTester tester, FocusNode trigger) async {
  trigger.requestFocus();
  await tester.pump();
  await tester.sendKeyEvent(LogicalKeyboardKey.enter);
  await tester.pumpAndSettle();
}

String? _focused() => FocusManager.instance.primaryFocus?.debugLabel;

Future<void> _key(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await tester.pump();
}

void main() {
  testWidgets('Up and Down move through the entries that are on, round the ends', (tester) async {
    final trigger = await _pump(tester);
    await _open(tester, trigger);
    expect(_focused(), 'Rename');

    await _key(tester, LogicalKeyboardKey.arrowDown);
    expect(_focused(), 'Duplicate');
    // Past the divider and the disabled entry.
    await _key(tester, LogicalKeyboardKey.arrowDown);
    expect(_focused(), 'Delete');
    await _key(tester, LogicalKeyboardKey.arrowDown);
    expect(_focused(), 'Rename');
    await _key(tester, LogicalKeyboardKey.arrowUp);
    expect(_focused(), 'Delete');
  });

  testWidgets('Home and End jump to the first and last entry', (tester) async {
    final trigger = await _pump(tester);
    await _open(tester, trigger);

    await _key(tester, LogicalKeyboardKey.end);
    expect(_focused(), 'Delete');
    await _key(tester, LogicalKeyboardKey.home);
    expect(_focused(), 'Rename');
  });

  testWidgets('Enter runs the focused entry after the menu closes', (tester) async {
    final ran = <String>[];
    final trigger = await _pump(tester, ran: ran);
    await _open(tester, trigger);

    await _key(tester, LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(ran, ['Duplicate']);
    expect(find.text('Rename'), findsNothing);
  });

  testWidgets('Escape closes it and the focus goes back to the button', (tester) async {
    final trigger = await _pump(tester);
    await _open(tester, trigger);
    expect(trigger.hasFocus, isFalse);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    expect(find.text('Rename'), findsNothing);
    expect(trigger.hasFocus, isTrue);
  });

  testWidgets('a disabled entry reads as disabled', (tester) async {
    final semantics = tester.ensureSemantics();
    final trigger = await _pump(tester);
    await _open(tester, trigger);

    expect(
      tester.getSemantics(find.text('Locked')),
      isSemantics(label: 'Locked', isButton: true, hasEnabledState: true, isEnabled: false),
    );
    expect(
      tester.getSemantics(find.text('Rename')),
      isSemantics(label: 'Rename', isButton: true, hasEnabledState: true, isEnabled: true),
    );
    semantics.dispose();
  });

  testWidgets('at double text size a long label is shown whole', (tester) async {
    final trigger = await _pump(tester, entries: [MenuEntry(_longLabel, () {})], textScale: 2);
    await _open(tester, trigger);

    final label = find.text(_longLabel);
    final painter = TextPainter(
      text: TextSpan(
        text: _longLabel,
        style: DefaultTextStyle.of(tester.element(label)).style
            .merge(tester.widget<Text>(label).style),
      ),
      textDirection: TextDirection.ltr,
      textScaler: const TextScaler.linear(2),
    )..layout();
    addTearDown(painter.dispose);
    expect(tester.getSize(label).width, greaterThanOrEqualTo(painter.width));
    // Still inside the window.
    expect(tester.getRect(label).right, lessThanOrEqualTo(tester.view.physicalSize.width));
  });

  testWidgets('a short menu keeps its 220 px', (tester) async {
    final trigger = await _pump(tester, entries: [MenuEntry('Rename', () {})]);
    await _open(tester, trigger);

    final card = find.ancestor(of: find.text('Rename'), matching: find.byType(Positioned));
    expect(tester.getSize(card.first).width, 220);
  });

  testWidgets('on a phone the menu rises as a sheet of finger-sized rows, the choice ticked', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    tester.view
      ..physicalSize = const Size(390, 844)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    try {
      final ran = <String>[];
      await _pump(
        tester,
        entries: [
          MenuEntry('Small', () => ran.add('Small')),
          MenuEntry('Large', () => ran.add('Large'), checked: true),
        ],
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();

      expect(find.byType(BottomSheet), findsOneWidget);
      final row = find.ancestor(of: find.text('Small'), matching: find.byType(ConstrainedBox));
      expect(tester.getSize(row.first).height, greaterThanOrEqualTo(48));
      expect(
        find.descendant(
          of: find.ancestor(of: find.text('Large'), matching: find.byType(Row)).first,
          matching: find.byIcon(AppIcons.chosen),
        ),
        findsOneWidget,
      );

      await tester.tap(find.text('Small'));
      await tester.pumpAndSettle();
      expect(ran, ['Small']);
      expect(find.byType(BottomSheet), findsNothing);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });
}
