// Opening pages in new tabs (docs/03 §4 item 10): Ctrl+click (⌘ on macOS) or a middle-click on
// a sidebar row, a search result, a crumb, a Tasks row or a recent page opens a tab behind the
// current one, with Shift in front; the shortcuts and their labels follow the platform.
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:cortexmd/src/ui/tasks/tasks_view.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Finder _inSidebar(String text) =>
    find.descendant(of: find.byType(Sidebar), matching: find.text(text));

// Taps `finder` with `keys` held.
Future<void> _tapHolding(WidgetTester tester, Finder finder, List<LogicalKeyboardKey> keys) async {
  for (final key in keys) {
    await tester.sendKeyDownEvent(key);
  }
  await tester.tap(finder);
  for (final key in keys.reversed) {
    await tester.sendKeyUpEvent(key);
  }
  await tester.pumpAndSettle();
}

Future<void> _middleClick(WidgetTester tester, Finder finder) async {
  await tester.tap(finder, buttons: kMiddleMouseButton);
  await tester.pumpAndSettle();
}

List<TabTarget> _tabs(WidgetTester tester) => [
  for (final tab in shellWorkspace(tester).tabs.tabs.value) tab.target.value,
];

TabTarget _current(WidgetTester tester) => shellWorkspace(tester).tabs.current.value;

void main() {
  group('a sidebar row', () {
    testWidgets('opens here on a plain click', (tester) async {
      await pumpShell(tester);
      await tester.tap(_inSidebar('Journal'));
      await tester.pumpAndSettle();
      expect(_tabs(tester), [const PageTarget('Journal.md', 'Journal')]);
    });

    testWidgets('opens in a tab behind with Ctrl held, keeping the view', (tester) async {
      await pumpShell(tester);
      await tester.tap(_inSidebar('Journal'));
      await tester.pumpAndSettle();

      await _tapHolding(tester, _inSidebar('Reading list'), [LogicalKeyboardKey.controlLeft]);

      expect(_tabs(tester), [
        const PageTarget('Journal.md', 'Journal'),
        const PageTarget('Reading list.md', 'Reading list'),
      ]);
      expect(_current(tester), const PageTarget('Journal.md', 'Journal'));
    });

    testWidgets('opens in a tab behind on a middle-click', (tester) async {
      await pumpShell(tester);
      await _middleClick(tester, _inSidebar('Journal'));
      expect(_tabs(tester), [const NewTabTarget(), const PageTarget('Journal.md', 'Journal')]);
      expect(_current(tester), const NewTabTarget());
    });

    testWidgets('opens in front with Ctrl and Shift', (tester) async {
      await pumpShell(tester);
      await _tapHolding(tester, _inSidebar('Journal'), [
        LogicalKeyboardKey.controlLeft,
        LogicalKeyboardKey.shiftLeft,
      ]);
      expect(_tabs(tester), [const NewTabTarget(), const PageTarget('Journal.md', 'Journal')]);
      expect(_current(tester), const PageTarget('Journal.md', 'Journal'));
    });
  });

  testWidgets('tabs opened behind in a row keep their order after the current one', (tester) async {
    await pumpShell(tester);
    shellWorkspace(tester).tabs.open(const PageTarget('Journal.md', 'Journal'));
    await tester.pumpAndSettle();
    shellWorkspace(tester).tabs.select(shellWorkspace(tester).tabs.tabs.value.first.id);
    await tester.pumpAndSettle();

    await _middleClick(tester, _inSidebar('Projects'));
    await _middleClick(tester, _inSidebar('Reading list'));

    expect(_tabs(tester), [
      const NewTabTarget(),
      const PageTarget('Projects.md', 'Projects'),
      const PageTarget('Reading list.md', 'Reading list'),
      const PageTarget('Journal.md', 'Journal'),
    ]);
    expect(_current(tester), const NewTabTarget());
  });

  testWidgets('a search result opens behind with Ctrl held and closes the palette', (tester) async {
    await pumpShell(tester);
    final workspace = shellWorkspace(tester);
    workspace.palette.show();
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, 'Reading');
    await tester.pumpAndSettle();

    await _tapHolding(
      tester,
      find.descendant(of: find.byType(ResultRow), matching: find.text('Reading list')),
      [LogicalKeyboardKey.controlLeft],
    );

    expect(_tabs(tester).last, const PageTarget('Reading list.md', 'Reading list'));
    expect(_current(tester), const NewTabTarget());
    expect(workspace.palette.open.value, isFalse);
  });

  testWidgets('a crumb opens behind on a middle-click', (tester) async {
    await pumpShell(tester);
    await shellWorkspace(tester).openPage('Projects/Native app.md', 'Native app');
    await tester.pumpAndSettle();

    final crumb = find.descendant(
      of: find.bySemanticsLabel('Breadcrumb'),
      matching: find.text('Projects'),
    );
    await _middleClick(tester, crumb);

    expect(_tabs(tester).last, const PageTarget('Projects.md', 'Projects'));
    expect(_current(tester), const PageTarget('Projects/Native app.md', 'Native app'));
  });

  testWidgets('a Tasks row opens its page behind with Ctrl held', (tester) async {
    final fake = FakeBackend()..taskItems.addAll(sampleTasks());
    await pumpShell(tester, backend: fake);
    await tester.tap(_inSidebar('Tasks'));
    await tester.pumpAndSettle();

    await _tapHolding(
      tester,
      find.descendant(of: find.byType(TaskRow), matching: find.text('Finish Middlemarch')),
      [LogicalKeyboardKey.controlLeft],
    );

    expect(_tabs(tester).last, const PageTarget('Reading list.md', 'Reading list'));
    expect(_current(tester), const TasksTarget());
  });

  group('on macOS', () {
    testWidgets('⌘+click opens behind and Ctrl+click opens here', (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
      await pumpShell(tester);
      await _tapHolding(tester, _inSidebar('Journal'), [LogicalKeyboardKey.metaLeft]);
      expect(_current(tester), const NewTabTarget());
      expect(_tabs(tester).last, const PageTarget('Journal.md', 'Journal'));

      await _tapHolding(tester, _inSidebar('Reading list'), [LogicalKeyboardKey.controlLeft]);
      expect(_current(tester), const PageTarget('Reading list.md', 'Reading list'));
      debugDefaultTargetPlatformOverride = null;
    });

    testWidgets('⌘T, ⌘W and ⌘1 work, and Ctrl+T does not', (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
      await pumpShell(tester);
      final tabs = shellWorkspace(tester).tabs;

      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyT);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pumpAndSettle();
      expect(tabs.tabs.value, hasLength(1));

      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyT);
      await tester.sendKeyEvent(LogicalKeyboardKey.digit1);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pumpAndSettle();
      expect(tabs.tabs.value, hasLength(2));
      expect(tabs.activeId.value, tabs.tabs.value.first.id);

      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyW);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pumpAndSettle();
      expect(tabs.tabs.value, hasLength(1));
      debugDefaultTargetPlatformOverride = null;
    });

    testWidgets('labels say ⌘', (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
      await pumpShell(tester);
      expect(find.text('⌘K'), findsOneWidget);
      expect(find.byTooltip('New tab (⌘T)'), findsOneWidget);
      debugDefaultTargetPlatformOverride = null;
    });
  });

  testWidgets('labels say Ctrl elsewhere', (tester) async {
    await pumpShell(tester);
    expect(find.text('Ctrl+K'), findsOneWidget);
    expect(find.byTooltip('New tab (Ctrl+T)'), findsOneWidget);
  });

  testWidgets('opening behind rebuilds one new tab face and no view, page or row', (tester) async {
    await pumpShell(tester);
    await tester.tap(_inSidebar('Journal'));
    await tester.pumpAndSettle();

    final counts = BuildCounts()..start();
    await _middleClick(tester, _inSidebar('Reading list'));
    counts.stop();

    expect(counts.of(TabFace), 1);
    expect(counts.of(MainArea), 0);
    expect(counts.of(PageBody), 0);
    expect(counts.of(RowBody), 0);
    expect(counts.of(Sidebar), 0);
  });
}
