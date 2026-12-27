// Larger text (the system's 200% and 300%): the sidebar's rows, the tab strip, the command
// palette and the phone's bottom bar grow with it and lay out without overflow; at the normal
// size they keep their heights.
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:cortexmd/src/ui/phone/bottom_nav.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/shell_harness.dart';

void _scaleText(WidgetTester tester, double scale) {
  tester.platformDispatcher.textScaleFactorTestValue = scale;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
}

const _phone = Size(390, 844);

void main() {
  group('sidebar', () {
    testDesktop('rows are 32 px at the normal size', (tester) async {
      await pumpShell(tester);
      expect(tester.getSize(find.byType(TreeRowTile).first).height, 32);
    });

    // 14 px text at 2x is 28; a line of it is 28 * 1.1 = 30.8, and 8 px above and below.
    testDesktop('rows grow with the text and nothing overflows', (tester) async {
      _scaleText(tester, 2);
      await pumpShell(tester);
      expect(tester.takeException(), isNull);
      expect(tester.getSize(find.byType(TreeRowTile).first).height, closeTo(46.8, 0.01));
      expect(find.byType(Sidebar), findsOneWidget);
    });

    // At 2x a line and its room come to 46.8, under the 48 px a finger needs.
    testWidgets('on a phone a row stays a finger tall at 200%', (tester) async {
      _scaleText(tester, 2);
      await pumpShell(tester, size: _phone);
      expect(tester.takeException(), isNull);
      expect(tester.getSize(find.byType(TreeRowTile).first).height, 48);
    });

    // The header's New page and the foot's names shorten rather than run past the edge.
    testWidgets('at 300% its header and foot lay out without overflow', (tester) async {
      _scaleText(tester, 3);
      await pumpShell(tester);
      expect(tester.takeException(), isNull);
    });

    // The smallest desktop window: the header, search and foot outgrow its height.
    testWidgets('at 300% in a 640 x 480 window nothing overflows', (tester) async {
      _scaleText(tester, 3);
      await pumpShell(tester, size: const Size(640, 480));
      expect(tester.takeException(), isNull);
    }, variant: TargetPlatformVariant.desktop());

    testWidgets('the search box is a named text field', (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpShell(tester);
      final box = find.descendant(of: find.byType(Sidebar), matching: find.byType(TextField));
      // Typed in, as an empty box says its hint after its name.
      await tester.enterText(box, 'plan');
      await tester.pumpAndSettle();
      expect(
        tester.getSemantics(box),
        isSemantics(isTextField: true, label: 'Search pages', value: 'plan'),
      );
      semantics.dispose();
    });
  });

  group('tab strip', () {
    testWidgets('is 40 px at the normal size', (tester) async {
      await pumpShell(tester);
      expect(tester.getSize(find.byType(TabStrip)).height, 40);
    });

    // 12 px text at 2x is 24; a line of it is 28.8, with 10 px above and below and 4 under.
    testWidgets('grows with the text, with many tabs open, and nothing overflows', (tester) async {
      _scaleText(tester, 2);
      await pumpShell(tester);
      final tabs = shellWorkspace(tester).tabs;
      for (var at = 1; at <= 9; at++) {
        tabs.open(PageTarget('Page $at.md', 'Page $at'));
      }
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(tester.getSize(find.byType(TabStrip)).height, closeTo(52.8, 0.01));
    });
  });

  group('command palette', () {
    Future<void> openPalette(WidgetTester tester) async {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pumpAndSettle();
    }

    testWidgets('a result row is 52 px at the normal size', (tester) async {
      await pumpShell(tester);
      await openPalette(tester);
      expect(tester.getSize(find.byType(ResultRow).first).height, 52);
    });

    // Rows grow with their lines and the list fits the window, scrolling the rest.
    for (final scale in [2.0, 3.0]) {
      testWidgets('at ${(scale * 100).toInt()}% its rows grow and nothing overflows', (
        tester,
      ) async {
        _scaleText(tester, scale);
        await pumpShell(tester);
        await openPalette(tester);
        expect(tester.takeException(), isNull);
        expect(tester.getSize(find.byType(ResultRow).first).height, greaterThan(52));
      });
    }
  });

  group('phone bottom bar', () {
    testWidgets('is 56 px at the normal size', (tester) async {
      await pumpShell(tester, size: _phone);
      expect(tester.getSize(find.byType(BottomNav)).height, bottomBarHeight);
    });

    // The pill grows to 56 and the name to 24 px, its line 1.25 times that: 56 + 2 gap + 30,
    // and 4 px above and below: 96.
    testWidgets('grows with the text, and its five places lay out whole', (tester) async {
      _scaleText(tester, 2);
      await pumpShell(tester, size: _phone);
      expect(tester.takeException(), isNull);
      expect(tester.getSize(find.byType(BottomNav)).height, closeTo(96, 0.01));
      expect(tester.getSize(find.byType(NavItem).first).height, closeTo(96, 0.01));
      expect(tester.getSize(find.byType(NavItem).first).width, 390 / 5);
    });
  });
}
