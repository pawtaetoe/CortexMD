// Many tabs (docs/03 §4 item 10): tabs narrow to their narrowest, then the strip scrolls by
// wheel, shift-wheel or trackpad with fading ends, the active tab scrolls into view, and
// "All open tabs" lists every tab to jump to; the tab keys keep working.
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/shell_harness.dart';

// Opens `count` more tabs, "Page 1" to "Page <count>", the last one active.
Future<void> _openTabs(WidgetTester tester, int count) async {
  final tabs = shellWorkspace(tester).tabs;
  for (var at = 1; at <= count; at++) {
    tabs.open(PageTarget('Page $at.md', 'Page $at'));
  }
  await tester.pumpAndSettle();
}

Finder _inStrip(Finder finder) => find.descendant(of: find.byType(TabStrip), matching: finder);

Finder _face(String title) =>
    find.ancestor(of: _inStrip(find.text(title)), matching: find.byType(TabFace)).first;

Rect _strip(WidgetTester tester) => tester.getRect(_inStrip(find.byType(SingleChildScrollView)));

// Whether the tab `title` shows whole inside the strip.
bool _inView(WidgetTester tester, String title) {
  final strip = _strip(tester);
  final tab = tester.getRect(_face(title));
  return tab.left >= strip.left - 0.5 && tab.right <= strip.right + 0.5;
}

ScrollPosition _scroll(WidgetTester tester) =>
    tester.state<ScrollableState>(_inStrip(find.byType(Scrollable))).position;

// The fades' opacities, start then end.
List<double> _fades(WidgetTester tester) => [
  for (final fade in tester.widgetList<AnimatedOpacity>(_inStrip(find.byType(AnimatedOpacity))))
    fade.opacity,
];

Future<void> _ctrl(WidgetTester tester, LogicalKeyboardKey key, {bool shift = false}) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
  await tester.sendKeyEvent(key);
  if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a few tabs keep their full width and no list button', (tester) async {
    await pumpShell(tester);
    await _openTabs(tester, 2);
    expect(tester.getSize(_face('Page 1')).width, closeTo(tabWidth - 2, 2));
    expect(find.bySemanticsLabel('All open tabs'), findsNothing);
  });

  testWidgets('tabs narrow as more open, down to their narrowest, before scrolling', (
    tester,
  ) async {
    await pumpShell(tester);
    // The strip is 1440 less the sidebar's 346 and its divider, and its buttons take some:
    // about 1,000 px for tabs, so six share it at 166 and seven at 143, over the narrowest
    // (132); eight scroll.
    await _openTabs(tester, 5);
    final six = tester.getSize(_face('Page 1')).width;
    expect(six, lessThan(tabWidth));
    await _openTabs(tester, 1);
    expect(tester.getSize(_face('Page 1')).width, lessThan(six));
    expect(_scroll(tester).maxScrollExtent, 0);
    expect(find.bySemanticsLabel('All open tabs'), findsNothing);

    await _openTabs(tester, 12);
    expect(tester.getSize(_face('Page 1')).width, closeTo(minTabWidth, 0.5));
    expect(_scroll(tester).maxScrollExtent, greaterThan(0));
    expect(find.bySemanticsLabel('All open tabs'), findsOneWidget);
  });

  testWidgets('the active tab scrolls into view, by keys too', (tester) async {
    await pumpShell(tester);
    await _openTabs(tester, 20);
    expect(_inView(tester, 'Page 20'), isTrue);

    await _ctrl(tester, LogicalKeyboardKey.digit1);
    expect(shellWorkspace(tester).tabs.current.value, const NewTabTarget());
    expect(_scroll(tester).pixels, 0);

    await _ctrl(tester, LogicalKeyboardKey.tab, shift: true);
    expect(_inView(tester, 'Page 20'), isTrue);

    await _ctrl(tester, LogicalKeyboardKey.tab);
    expect(_scroll(tester).pixels, 0);

    await _ctrl(tester, LogicalKeyboardKey.digit9);
    expect(_inView(tester, 'Page 20'), isTrue);
  });

  testWidgets('a wheel turn scrolls the strip sideways, and the ends fade', (tester) async {
    await pumpShell(tester);
    await _openTabs(tester, 20);
    await _ctrl(tester, LogicalKeyboardKey.digit1);
    expect(_fades(tester), [0, 1]);

    final pointer = TestPointer(1, PointerDeviceKind.mouse);
    await tester.sendEventToBinding(pointer.hover(_strip(tester).center));
    await tester.sendEventToBinding(pointer.scroll(const Offset(0, 300)));
    await tester.pumpAndSettle();
    expect(_scroll(tester).pixels, closeTo(300, 0.01));
    expect(_fades(tester), [1, 1]);

    // Sideways (shift-wheel, a trackpad's swipe) goes the same way.
    await tester.sendEventToBinding(pointer.scroll(const Offset(100000, 0)));
    await tester.pumpAndSettle();
    expect(_scroll(tester).pixels, _scroll(tester).maxScrollExtent);
    expect(_fades(tester), [1, 0]);
  });

  testWidgets('All open tabs lists each tab with the active one checked', (tester) async {
    await pumpShell(tester);
    await _openTabs(tester, 20);
    await tester.tap(find.bySemanticsLabel('All open tabs'));
    await tester.pumpAndSettle();

    final menu = find.bySemanticsLabel('Menu').last;
    final titles = [
      for (final text in tester.widgetList<Text>(
        find.descendant(of: menu, matching: find.byType(Text)),
      ))
        text.data,
    ];
    expect(titles, ['New tab', for (var at = 1; at <= 20; at++) 'Page $at']);
    expect(find.descendant(of: menu, matching: find.byIcon(AppIcons.chosen)), findsOneWidget);
    expect(
      tester.getSemantics(find.descendant(of: menu, matching: find.text('Page 20'))),
      isSemantics(isChecked: true),
    );
    expect(find.descendant(of: menu, matching: find.byIcon(AppIcons.page)), findsNWidgets(20));

    await tester.tap(find.descendant(of: menu, matching: find.text('Page 2')));
    await tester.pumpAndSettle();
    expect(shellWorkspace(tester).tabs.current.value, const PageTarget('Page 2.md', 'Page 2'));
    expect(_inView(tester, 'Page 2'), isTrue);
  });

  group('render scope', () {
    testWidgets('switching tabs in a full strip rebuilds the two faces whose mark moved', (
      tester,
    ) async {
      await pumpShell(tester);
      await _openTabs(tester, 20);

      final counts = BuildCounts()..start();
      await _ctrl(tester, LogicalKeyboardKey.digit1);
      counts.stop();

      expect(counts.of(TabFace), 2);
      expect(counts.of(TabChip), 0);
      expect(counts.of(TabStrip), 0);
      expect(counts.of(Sidebar), 0);
      expect(counts.of(RowBody), 0);
    });

    testWidgets('scrolling the strip rebuilds no tab, page or row', (tester) async {
      await pumpShell(tester);
      await tester.tap(find.descendant(of: find.byType(Sidebar), matching: find.text('Journal')));
      await tester.pumpAndSettle();
      await _openTabs(tester, 20);
      await _ctrl(tester, LogicalKeyboardKey.digit1);

      final pointer = TestPointer(1, PointerDeviceKind.mouse);
      await tester.sendEventToBinding(pointer.hover(_strip(tester).center));
      await tester.pumpAndSettle();

      final counts = BuildCounts()..start();
      await tester.sendEventToBinding(pointer.scroll(const Offset(0, 300)));
      await tester.pumpAndSettle();
      counts.stop();

      // Only tabs the still pointer's hover leaves or reaches as the strip glides under it,
      // once each for their ×: the one it started on, those it passed, and the last.
      final faces = counts.of(TabFace);
      expect(faces, greaterThanOrEqualTo(2));
      expect(faces.isEven, isTrue);
      expect(counts.of(TabChip), faces);
      expect(counts.of(TabStrip), 0);
      expect(counts.of(PageBody), 0);
      expect(counts.of(MainArea), 0);
    });

    testWidgets('opening a tab rebuilds no other tab\'s face', (tester) async {
      await pumpShell(tester);
      await _openTabs(tester, 20);

      final counts = BuildCounts()..start();
      await _openTabs(tester, 1);
      counts.stop();

      // The new tab's, and the one that was active.
      expect(counts.of(TabFace), 2);
      expect(counts.of(TabStrip), 0);
    });
  });
}
