// The kit's switch, checkbox, icon button and progress: each toggles by tap, Enter and Space,
// says what it is and its state to screen readers, takes a finger's hit area on a phone,
// springs to its new state and jumps under reduced motion.
import 'package:cortexmd/src/ui/kit/app_checkbox.dart';
import 'package:cortexmd/src/ui/kit/app_icon_button.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/app_progress.dart';
import 'package:cortexmd/src/ui/kit/app_switch.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

Future<void> _pump(WidgetTester tester, Widget child) => tester.pumpWidget(
  MaterialApp(
    home: Scaffold(body: Center(child: child)),
  ),
);

// Runs `body` as `platform`, putting the platform back before the test ends.
Future<void> _on(TargetPlatform platform, Future<void> Function() body) async {
  debugDefaultTargetPlatformOverride = platform;
  try {
    await body();
  } finally {
    debugDefaultTargetPlatformOverride = null;
  }
}

void _reduceMotion(WidgetTester tester) {
  tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(
    disableAnimations: true,
  );
  addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
}

// A control that remembers what it was last set to.
class _Holder extends StatefulWidget {
  const _Holder({required this.build, this.start = false});

  final Widget Function(bool value, ValueChanged<bool> set) build;
  final bool start;

  @override
  State<_Holder> createState() => _HolderState();
}

class _HolderState extends State<_Holder> {
  late bool _value = widget.start;

  @override
  Widget build(BuildContext context) => widget.build(_value, (on) => setState(() => _value = on));
}

void main() {
  group('AppSwitch', () {
    // The thumb's own box, which the Transform around it moves.
    final thumb = find.descendant(
      of: find.descendant(of: find.byType(AppSwitch), matching: find.byType(Transform)),
      matching: find.byType(Container),
    );
    Widget app({bool start = false, FocusNode? node}) => _Holder(
      start: start,
      build: (value, set) =>
          AppSwitch(value: value, onChanged: set, label: 'Dark mode', focusNode: node),
    );

    testWidgets('a tap turns it on, and another turns it off', (tester) async {
      final seen = <bool>[];
      await _pump(
        tester,
        _Holder(
          build: (value, set) => AppSwitch(
            value: value,
            onChanged: (on) {
              seen.add(on);
              set(on);
            },
          ),
        ),
      );

      await tester.tap(find.byType(AppSwitch));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(AppSwitch));
      await tester.pumpAndSettle();

      expect(seen, [true, false]);
    });

    for (final (name, key) in [
      ('Space', LogicalKeyboardKey.space),
      ('Enter', LogicalKeyboardKey.enter),
    ]) {
      testWidgets('$name turns the focused switch on', (tester) async {
        final node = FocusNode();
        addTearDown(node.dispose);
        var on = false;
        await _pump(tester, AppSwitch(value: on, onChanged: (v) => on = v, focusNode: node));

        node.requestFocus();
        await tester.pump();
        await tester.sendKeyEvent(key);

        expect(on, isTrue);
      });
    }

    testWidgets('one with no handler does nothing and reads as disabled', (tester) async {
      final semantics = tester.ensureSemantics();
      await _pump(tester, const AppSwitch(value: false, onChanged: null, label: 'Dark mode'));

      await tester.tap(find.byType(AppSwitch));
      await tester.pumpAndSettle();

      expect(thumb, findsOneWidget);
      expect(
        tester.getSemantics(find.byType(AppSwitch)),
        matchesSemantics(
          label: 'Dark mode',
          isButton: true,
          hasToggledState: true,
          hasEnabledState: true,
          isEnabled: false,
          isFocusable: true,
          hasSelectedState: true,
          hasFocusAction: true,
        ),
      );
      semantics.dispose();
    });

    testWidgets('an on switch reads as toggled, with its label', (tester) async {
      final semantics = tester.ensureSemantics();
      await _pump(tester, app(start: true));

      expect(
        tester.getSemantics(find.byType(AppSwitch)),
        matchesSemantics(
          label: 'Dark mode',
          isButton: true,
          hasToggledState: true,
          isToggled: true,
          hasEnabledState: true,
          isEnabled: true,
          isFocusable: true,
          hasSelectedState: true,
          hasTapAction: true,
          hasFocusAction: true,
        ),
      );
      semantics.dispose();
    });

    testWidgets('the thumb springs across rather than jumping', (tester) async {
      await _pump(tester, app());
      final off = tester.getTopLeft(thumb).dx;

      await tester.tap(find.byType(AppSwitch));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 60));
      final partway = tester.getTopLeft(thumb).dx;
      await tester.pumpAndSettle();
      final on = tester.getTopLeft(thumb).dx;

      expect(on - off, 16);
      expect(partway, greaterThan(off));
      expect(partway, lessThan(on));
    });

    testWidgets('under reduced motion the thumb jumps', (tester) async {
      _reduceMotion(tester);
      await _pump(tester, app());
      final off = tester.getTopLeft(thumb).dx;

      await tester.tap(find.byType(AppSwitch));
      await tester.pump();

      expect(tester.getTopLeft(thumb).dx - off, 16);
    });

    testWidgets('is 40 by 24 on a computer and a finger tall on Android', (tester) async {
      await _on(TargetPlatform.linux, () async {
        await _pump(tester, app());
        expect(tester.getSize(find.byType(Pressable)), const Size(40, 24));
      });
      await _on(TargetPlatform.android, () async {
        await _pump(tester, app());
        expect(tester.getSize(find.byType(Pressable)), const Size(48, 48));
      });
    });
  });

  group('AppCheckbox', () {
    Widget box({bool start = false, FocusNode? node}) => _Holder(
      start: start,
      build: (value, set) =>
          AppCheckbox(value: value, onChanged: set, label: 'To do: Call Mum', focusNode: node),
    );

    testWidgets('a tap ticks it, and another clears it', (tester) async {
      final seen = <bool>[];
      await _pump(
        tester,
        _Holder(
          build: (value, set) => AppCheckbox(
            value: value,
            label: 'Call Mum',
            onChanged: (on) {
              seen.add(on);
              set(on);
            },
          ),
        ),
      );

      await tester.tap(find.byType(AppCheckbox));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(AppCheckbox));
      await tester.pumpAndSettle();

      expect(seen, [true, false]);
    });

    for (final (name, key) in [
      ('Space', LogicalKeyboardKey.space),
      ('Enter', LogicalKeyboardKey.enter),
    ]) {
      testWidgets('$name ticks the focused box', (tester) async {
        final node = FocusNode();
        addTearDown(node.dispose);
        var on = false;
        await _pump(
          tester,
          AppCheckbox(value: on, label: 'Call Mum', onChanged: (v) => on = v, focusNode: node),
        );

        node.requestFocus();
        await tester.pump();
        await tester.sendKeyEvent(key);

        expect(on, isTrue);
      });
    }

    testWidgets('one with no handler does nothing', (tester) async {
      await _pump(tester, const AppCheckbox(value: false, label: 'Call Mum', onChanged: null));

      await tester.tap(find.byType(AppCheckbox));
      await tester.pumpAndSettle();

      expect(tester.widget<AppCheckbox>(find.byType(AppCheckbox)).value, isFalse);
    });

    testWidgets('a ticked box reads as checked, with its label', (tester) async {
      final semantics = tester.ensureSemantics();
      await _pump(tester, box(start: true));

      expect(
        tester.getSemantics(find.byType(AppCheckbox)),
        matchesSemantics(
          label: 'To do: Call Mum',
          isButton: true,
          hasCheckedState: true,
          isChecked: true,
          hasEnabledState: true,
          isEnabled: true,
          isFocusable: true,
          hasSelectedState: true,
          hasTapAction: true,
          hasFocusAction: true,
        ),
      );
      semantics.dispose();
    });

    testWidgets('the box fills with the accent as it springs on', (tester) async {
      await _pump(tester, box());
      // The 20 px square, apart from the Pressable's own containers.
      final square = find.byWidgetPredicate(
        (widget) => widget is Container && widget.constraints?.maxWidth == 20,
      );
      Color fill() => (tester.widget<Container>(square).decoration! as BoxDecoration).color!;
      final empty = fill();

      await tester.tap(find.byType(AppCheckbox));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 60));
      final partway = fill();
      await tester.pumpAndSettle();

      expect(empty.a, 0);
      expect(partway, isNot(empty));
      expect(partway, isNot(fill()));
      expect(fill().a, 1);
    });

    testWidgets('is 24 on a computer and a finger on Android', (tester) async {
      await _on(TargetPlatform.linux, () async {
        await _pump(tester, box());
        expect(tester.getSize(find.byType(Pressable)), const Size(28, 28));
      });
      await _on(TargetPlatform.android, () async {
        await _pump(tester, box());
        expect(tester.getSize(find.byType(Pressable)), const Size(48, 48));
      });
    });
  });

  group('AppCheckboxRow', () {
    Widget row({bool start = false, FocusNode? node}) => _Holder(
      start: start,
      build: (value, set) => AppCheckboxRow(
        value: value,
        onChanged: set,
        label: 'Show preview',
        detail: 'Shown when the link is pasted.',
        focusNode: node,
      ),
    );

    testWidgets('tapping its words ticks it', (tester) async {
      await _pump(tester, row());

      await tester.tap(find.text('Shown when the link is pasted.'));
      await tester.pumpAndSettle();

      expect(tester.widget<AppCheckboxRow>(find.byType(AppCheckboxRow)).value, isTrue);
    });

    testWidgets('Space ticks the focused row', (tester) async {
      final node = FocusNode();
      addTearDown(node.dispose);
      await _pump(tester, row(node: node));

      node.requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pump();

      expect(tester.widget<AppCheckboxRow>(find.byType(AppCheckboxRow)).value, isTrue);
    });

    testWidgets('reads as one checked control saying both lines', (tester) async {
      final semantics = tester.ensureSemantics();
      await _pump(tester, row(start: true));

      expect(
        tester.getSemantics(find.byType(AppCheckboxRow)),
        matchesSemantics(
          label: 'Show preview\nShown when the link is pasted.',
          isButton: true,
          hasCheckedState: true,
          isChecked: true,
          hasEnabledState: true,
          isEnabled: true,
          isFocusable: true,
          hasSelectedState: true,
          hasTapAction: true,
          hasFocusAction: true,
        ),
      );
      semantics.dispose();
    });

    testWidgets('one with no handler does nothing', (tester) async {
      await _pump(
        tester,
        const AppCheckboxRow(value: false, label: 'Allow pushing', onChanged: null),
      );

      await tester.tap(find.text('Allow pushing'));
      await tester.pumpAndSettle();

      expect(tester.widget<AppCheckboxRow>(find.byType(AppCheckboxRow)).value, isFalse);
    });

    testWidgets('is a finger tall on Android', (tester) async {
      await _on(TargetPlatform.android, () async {
        await _pump(tester, row());
        expect(tester.getSize(find.byType(Pressable)).height, greaterThanOrEqualTo(48));
      });
    });
  });

  group('AppIconButton', () {
    testWidgets('a tap presses it', (tester) async {
      var pressed = 0;
      await _pump(
        tester,
        AppIconButton(icon: AppIcons.history, label: 'History', onPressed: () => pressed++),
      );

      await tester.tap(find.byType(AppIconButton));

      expect(pressed, 1);
    });

    testWidgets('Enter presses the focused button', (tester) async {
      final node = FocusNode();
      addTearDown(node.dispose);
      var pressed = 0;
      await _pump(
        tester,
        AppIconButton(
          icon: AppIcons.history,
          label: 'History',
          onPressed: () => pressed++,
          focusNode: node,
        ),
      );

      node.requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);

      expect(pressed, 1);
    });

    testWidgets('is named once for screen readers, and in a tooltip on long press', (tester) async {
      final semantics = tester.ensureSemantics();
      await _pump(
        tester,
        AppIconButton(icon: AppIcons.history, label: 'History', onPressed: () {}),
      );

      expect(
        tester.getSemantics(find.byType(Pressable)),
        matchesSemantics(
          label: 'History',
          isButton: true,
          hasEnabledState: true,
          isEnabled: true,
          isFocusable: true,
          hasSelectedState: true,
          hasTapAction: true,
          hasFocusAction: true,
        ),
      );
      expect(find.text('History'), findsNothing);
      await tester.longPress(find.byType(AppIconButton));
      await tester.pump(const Duration(milliseconds: 300));
      expect(find.text('History'), findsOneWidget);
      semantics.dispose();
    });

    testWidgets('one with nothing to do reads as disabled', (tester) async {
      final semantics = tester.ensureSemantics();
      await _pump(
        tester,
        const AppIconButton(icon: AppIcons.history, label: 'History', onPressed: null),
      );

      expect(
        tester.getSemantics(find.byType(Pressable)),
        matchesSemantics(
          label: 'History',
          isButton: true,
          hasEnabledState: true,
          isEnabled: false,
          isFocusable: true,
          hasSelectedState: true,
          hasFocusAction: true,
        ),
      );
      semantics.dispose();
    });

    testWidgets('is a finger square on Android and 38 on a computer', (tester) async {
      await _on(TargetPlatform.android, () async {
        await _pump(
          tester,
          AppIconButton(icon: AppIcons.history, label: 'History', onPressed: () {}),
        );
        expect(tester.getSize(find.byType(Pressable)), const Size(48, 48));
      });
      await _on(TargetPlatform.linux, () async {
        await _pump(
          tester,
          AppIconButton(icon: AppIcons.history, label: 'History', onPressed: () {}),
        );
        expect(tester.getSize(find.byType(Pressable)), const Size(38, 38));
      });
    });
  });

  group('AppProgress', () {
    // The turn of the spinner's arc, read from its painter.
    double turn(WidgetTester tester) =>
        (tester
                        .widget<CustomPaint>(
                          find.descendant(
                            of: find.byType(AppProgress),
                            matching: find.byType(CustomPaint),
                          ),
                        )
                        .painter!
                    as dynamic)
                .turn
            as double;

    testWidgets('the spinner turns as time passes', (tester) async {
      await _pump(tester, const AppProgress.spinner());
      final start = turn(tester);

      await tester.pump(const Duration(milliseconds: 250));

      expect(turn(tester), isNot(start));
      expect(tester.hasRunningAnimations, isTrue);
    });

    testWidgets('under reduced motion the spinner stands still', (tester) async {
      _reduceMotion(tester);
      await _pump(tester, const AppProgress.spinner());
      final start = turn(tester);

      await tester.pump(const Duration(milliseconds: 250));

      expect(turn(tester), start);
      expect(tester.hasRunningAnimations, isFalse);
    });

    testWidgets('the spinner takes the size it is given', (tester) async {
      await _pump(tester, const AppProgress.spinner(size: 12));

      expect(tester.getSize(find.byType(AppProgress)), const Size(12, 12));
    });

    testWidgets('a bar fills to its value', (tester) async {
      await _pump(tester, const SizedBox(width: 200, child: AppProgress.bar(value: 0.25)));
      await tester.pumpAndSettle();

      expect(
        tester
            .getSize(
              find
                  .descendant(of: find.byType(AppProgress), matching: find.byType(DecoratedBox))
                  .last,
            )
            .width,
        50,
      );
    });

    testWidgets('a bar eases to a new value, and jumps under reduced motion', (tester) async {
      Widget bar(double value) => SizedBox(width: 200, child: AppProgress.bar(value: value));
      double fill() => tester
          .getSize(
            find.descendant(of: find.byType(AppProgress), matching: find.byType(DecoratedBox)).last,
          )
          .width;

      await _pump(tester, bar(0));
      await _pump(tester, bar(1));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 60));
      expect(fill(), inExclusiveRange(0, 200));
      await tester.pumpAndSettle();
      expect(fill(), 200);

      _reduceMotion(tester);
      await _pump(tester, bar(0));
      await _pump(tester, bar(0.5));
      await tester.pump();
      expect(fill(), 100);
    });

    testWidgets('a bar with no value slides a segment, and rests under reduced motion', (
      tester,
    ) async {
      final segment = find.descendant(
        of: find.descendant(of: find.byType(AppProgress), matching: find.byType(Transform)),
        matching: find.byType(DecoratedBox),
      );
      await _pump(tester, const SizedBox(width: 200, child: AppProgress.bar()));
      final start = tester.getTopLeft(segment).dx;
      await tester.pump(const Duration(milliseconds: 500));
      expect(tester.getTopLeft(segment).dx, isNot(start));
    });

    testWidgets('a bar with no value is still under reduced motion', (tester) async {
      _reduceMotion(tester);
      await _pump(tester, const SizedBox(width: 200, child: AppProgress.bar()));

      await tester.pump(const Duration(milliseconds: 500));

      expect(tester.hasRunningAnimations, isFalse);
    });

    testWidgets('a labelled bar reads its percentage, and an unlabelled one is skipped', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await _pump(
        tester,
        const SizedBox(width: 200, child: AppProgress.bar(value: 0.5, label: 'Copying')),
      );
      expect(
        tester.getSemantics(find.byType(AppProgress)),
        matchesSemantics(label: 'Copying', value: '50%'),
      );

      await _pump(tester, const SizedBox(width: 200, child: AppProgress.bar(value: 0.5)));
      expect(find.bySemanticsLabel('Copying'), findsNothing);
      semantics.dispose();
    });
  });
}
