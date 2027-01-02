// A tab under the pointer: its fill fades out in its own hue, its × sits at its end, and the ×
// takes a fill and ink of its own.
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/shell_harness.dart';

final _face = find.byWidgetPredicate(
  (widget) => widget is TabFace && tabTitle(widget.target) == 'Plan',
);
final _close = find.descendant(of: _face, matching: find.byIcon(AppIcons.close));
final _closeButton = find.ancestor(of: _close, matching: find.byType(Pressable)).first;
final _tabButton = find.descendant(of: _face, matching: find.byType(Pressable)).first;

// The fill painted now, midway through a fade too.
Color _fill(WidgetTester tester, Finder button) {
  final box = find.descendant(of: button, matching: find.byType(DecoratedBox)).first;
  return (tester.widget<DecoratedBox>(box).decoration as BoxDecoration).color!;
}

// Opens the short-titled tab "Plan" behind another one, with a mouse away from both.
Future<TestGesture> _openPlan(WidgetTester tester) async {
  await pumpShell(tester);
  final tabs = shellWorkspace(tester).tabs;
  tabs.open(const PageTarget('Plan.md', 'Plan'));
  tabs.open(const PageTarget('Other.md', 'Other'));
  await tester.pumpAndSettle();
  final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
  await mouse.addPointer(location: const Offset(700, 800));
  return mouse;
}

void main() {
  testDesktop('a tab the pointer leaves fades out without changing hue', (tester) async {
    final mouse = await _openPlan(tester);
    await mouse.moveTo(tester.getCenter(_face));
    await tester.pumpAndSettle();
    final hover = Palette.of(tester.element(_face)).hover;
    expect(_fill(tester, _tabButton), hover);

    await mouse.moveTo(const Offset(700, 800));
    await tester.pump();
    var alpha = 1.0;
    for (var step = 0; step < 8; step++) {
      await tester.pump(const Duration(milliseconds: 16));
      final fill = _fill(tester, _tabButton);
      expect(fill.r, closeTo(hover.r, 0.01));
      expect(fill.g, closeTo(hover.g, 0.01));
      expect(fill.b, closeTo(hover.b, 0.01));
      expect(fill.a, lessThanOrEqualTo(alpha));
      alpha = fill.a;
    }
    expect(alpha, 0);
  });

  testDesktop('the × sits at the end of a tab with a short title', (tester) async {
    await _openPlan(tester);
    final gap = tester.getRect(_tabButton).right - tester.getRect(_closeButton).right;
    expect(gap, Space.xs);
  });

  testDesktop('the × under the pointer looks apart from the tab under it', (tester) async {
    final mouse = await _openPlan(tester);
    final palette = Palette.of(tester.element(_face));
    await mouse.moveTo(tester.getCenter(_face));
    await tester.pumpAndSettle();
    expect(_fill(tester, _closeButton).a, 0);
    expect(tester.widget<Icon>(_close).color, palette.muted);

    await mouse.moveTo(tester.getCenter(_close));
    await tester.pumpAndSettle();
    expect(_fill(tester, _tabButton), palette.hover);
    expect(_fill(tester, _closeButton), palette.selected);
    expect(tester.widget<Icon>(_close).color, palette.text);
  });
}
