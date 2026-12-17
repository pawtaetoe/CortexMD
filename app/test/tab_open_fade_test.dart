// A tab opened since the last change fades in, once; the tabs already open, and any left
// after a close, don't.
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/kit/flip.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/shell_harness.dart';

Finder get _slides => find.descendant(of: find.byType(TabStrip), matching: find.byType(FlipSlide));

// Which tabs, left to right, are marked to fade in.
List<bool> _fading(WidgetTester tester) => [
  for (final slide in tester.widgetList<FlipSlide>(_slides)) slide.fadeIn,
];

double _opacity(WidgetTester tester, int at) => tester
    .widget<Opacity>(find.descendant(of: _slides.at(at), matching: find.byType(Opacity)).first)
    .opacity;

void main() {
  testWidgets('only the tab just opened fades in, and only until the next change', (tester) async {
    await pumpShell(tester);
    final tabs = shellWorkspace(tester).tabs;
    expect(_fading(tester), [false]);

    tabs.open(const PageTarget('Page 1.md', 'Page 1'));
    await tester.pump();
    expect(_fading(tester), [false, true]);
    // Part way through, the new tab is faint and the one beside it whole.
    await tester.pump(const Duration(milliseconds: 40));
    await tester.pump(const Duration(milliseconds: 40));
    expect(_opacity(tester, 1), inExclusiveRange(0, 1));
    expect(_opacity(tester, 0), 1);
    await tester.pumpAndSettle();
    expect(_opacity(tester, 1), 1);

    tabs.open(const PageTarget('Page 2.md', 'Page 2'));
    await tester.pumpAndSettle();
    expect(_fading(tester), [false, false, true]);
  });

  testWidgets('closing a tab fades none in', (tester) async {
    await pumpShell(tester);
    final tabs = shellWorkspace(tester).tabs;
    tabs.open(const PageTarget('Page 1.md', 'Page 1'));
    tabs.open(const PageTarget('Page 2.md', 'Page 2'));
    await tester.pumpAndSettle();

    tabs.close(tabs.tabs.value[1].id);
    await tester.pump();
    expect(_fading(tester), [false, false]);
    await tester.pumpAndSettle();
  });
}
