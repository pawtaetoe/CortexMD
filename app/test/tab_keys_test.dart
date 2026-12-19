// The tab strip's keys (docs/03 §4 item 10, Keyboard): one tab stop on the active tab; ←/→
// move focus round the ends, Home and End go to the first and last, Enter shows the focused
// tab and Delete or Backspace closes it, focus going to the tab shown after.
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/shell_harness.dart';

// Opens "Page 1" to "Page 3" after the New tab, the last one active.
Future<TabsState> _threeTabs(WidgetTester tester) async {
  await pumpShell(tester);
  final tabs = shellWorkspace(tester).tabs;
  for (var at = 1; at <= 3; at++) {
    tabs.open(PageTarget('Page $at.md', 'Page $at'));
  }
  await tester.pumpAndSettle();
  return tabs;
}

FocusNode _node(WidgetTester tester, String title) => tester
    .widget<TabFace>(
      find.ancestor(
        of: find.descendant(of: find.byType(TabStrip), matching: find.text(title)),
        matching: find.byType(TabFace),
      ),
    )
    .focusNode!;

// The title of the tab holding focus, if one does.
String? _focused(WidgetTester tester) {
  for (final title in ['New tab', 'Page 1', 'Page 2', 'Page 3']) {
    if (find.descendant(of: find.byType(TabStrip), matching: find.text(title)).evaluate().isEmpty) {
      continue;
    }
    if (_node(tester, title).hasFocus) return title;
  }
  return null;
}

Future<void> _key(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('only the active tab is in the Tab order', (tester) async {
    await _threeTabs(tester);
    expect(_node(tester, 'Page 3').skipTraversal, isFalse);
    expect(_node(tester, 'Page 1').skipTraversal, isTrue);
    expect(_node(tester, 'New tab').skipTraversal, isTrue);
  });

  testWidgets('arrows move focus along the tabs, round from the ends', (tester) async {
    final tabs = await _threeTabs(tester);
    _node(tester, 'Page 3').requestFocus();
    await tester.pump();

    await _key(tester, LogicalKeyboardKey.arrowRight);
    expect(_focused(tester), 'New tab');
    // Focus moves; the shown tab doesn't.
    expect(tabs.current.value, const PageTarget('Page 3.md', 'Page 3'));
    // The tab stop follows focus.
    expect(_node(tester, 'New tab').skipTraversal, isFalse);
    expect(_node(tester, 'Page 3').skipTraversal, isTrue);

    await _key(tester, LogicalKeyboardKey.arrowLeft);
    expect(_focused(tester), 'Page 3');
    await _key(tester, LogicalKeyboardKey.arrowLeft);
    expect(_focused(tester), 'Page 2');
  });

  testWidgets('Home and End go to the first and last tab', (tester) async {
    await _threeTabs(tester);
    _node(tester, 'Page 2').requestFocus();
    await tester.pump();

    await _key(tester, LogicalKeyboardKey.home);
    expect(_focused(tester), 'New tab');
    await _key(tester, LogicalKeyboardKey.end);
    expect(_focused(tester), 'Page 3');
  });

  testWidgets('Enter shows the focused tab', (tester) async {
    final tabs = await _threeTabs(tester);
    _node(tester, 'Page 3').requestFocus();
    await tester.pump();
    await _key(tester, LogicalKeyboardKey.home);
    await _key(tester, LogicalKeyboardKey.arrowRight);
    await _key(tester, LogicalKeyboardKey.enter);
    expect(tabs.current.value, const PageTarget('Page 1.md', 'Page 1'));
  });

  testWidgets('Delete closes the focused tab and focus goes to the tab shown', (tester) async {
    final tabs = await _threeTabs(tester);
    _node(tester, 'Page 3').requestFocus();
    await tester.pump();

    await _key(tester, LogicalKeyboardKey.delete);
    expect(tabs.tabs.value.map((tab) => tabTitle(tab.target.value)), [
      'New tab',
      'Page 1',
      'Page 2',
    ]);
    expect(_focused(tester), 'Page 2');
    expect(_node(tester, 'Page 2').skipTraversal, isFalse);

    // A tab that isn't shown closes too, the shown one staying.
    await _key(tester, LogicalKeyboardKey.home);
    await _key(tester, LogicalKeyboardKey.delete);
    expect(tabs.tabs.value.length, 2);
    expect(tabs.current.value, const PageTarget('Page 2.md', 'Page 2'));
    expect(_focused(tester), 'Page 2');
  });

  testWidgets('Backspace closes the focused tab', (tester) async {
    final tabs = await _threeTabs(tester);
    _node(tester, 'Page 3').requestFocus();
    await tester.pump();
    await _key(tester, LogicalKeyboardKey.arrowLeft);

    await _key(tester, LogicalKeyboardKey.backspace);
    expect(tabs.tabs.value.map((tab) => tabTitle(tab.target.value)), [
      'New tab',
      'Page 1',
      'Page 3',
    ]);
    expect(tabs.current.value, const PageTarget('Page 3.md', 'Page 3'));
    expect(_focused(tester), 'Page 3');
  });

  testWidgets('Alt+→ still moves the tab rather than focus', (tester) async {
    final tabs = await _threeTabs(tester);
    _node(tester, 'Page 1').requestFocus();
    await tester.pump();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
    await tester.pumpAndSettle();
    expect(tabs.tabs.value.map((tab) => tabTitle(tab.target.value)), [
      'New tab',
      'Page 2',
      'Page 1',
      'Page 3',
    ]);
    expect(_focused(tester), 'Page 1');
  });

  testWidgets('a key with no tab focused does nothing to the tabs', (tester) async {
    final tabs = await _threeTabs(tester);
    await _key(tester, LogicalKeyboardKey.delete);
    expect(tabs.tabs.value.length, 4);
  });

  testWidgets('moving focus along the tabs rebuilds no tab face, chip, strip or page', (
    tester,
  ) async {
    await _threeTabs(tester);
    _node(tester, 'Page 3').requestFocus();
    await tester.pump();

    final counts = BuildCounts()..start();
    await _key(tester, LogicalKeyboardKey.arrowLeft);
    await _key(tester, LogicalKeyboardKey.home);
    counts.stop();

    expect(counts.of(TabFace), 0);
    expect(counts.of(TabChip), 0);
    expect(counts.of(TabStrip), 0);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(PageBody), 0);
    expect(counts.of(MainArea), 0);
  });
}
