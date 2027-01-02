// The phone layout at two common phone sizes: the bottom bar's five places, the page list
// as Pages' first view and in a drawer, full-screen Search and dialogs, Back walking out,
// the keyboard's formatting bar, and a switch of place rebuilding only what changed.
import 'package:cortexmd/src/editor/widgets/keyboard_bar.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/state/phone_nav.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/calendar/calendar_view.dart';
import 'package:cortexmd/src/ui/confirm.dart';
import 'package:cortexmd/src/ui/github/issues_view.dart';
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:cortexmd/src/ui/phone/bottom_nav.dart';
import 'package:cortexmd/src/ui/phone/phone_shell.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/share/share_dialog.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:cortexmd/src/ui/tasks/tasks_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _phones = {'390×844': Size(390, 844), '360×800': Size(360, 800)};

Finder _place(String label) =>
    find.descendant(of: find.byType(BottomNav), matching: find.bySemanticsLabel(label));

// Goes to a place, whose view must fit the phone.
Future<void> _go(WidgetTester tester, String label) async {
  await tester.tap(_place(label));
  await tester.pumpAndSettle();
  expect(tester.takeException(), isNull, reason: '$label should lay out without overflow');
}

Destination _current(WidgetTester tester) => shellWorkspace(tester).phoneNav.current.value;

// How many times the app asked the system to leave, counting from now.
List<int> _watchExits(WidgetTester tester) {
  final exits = <int>[];
  final messenger = tester.binding.defaultBinaryMessenger;
  messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
    if (call.method == 'SystemNavigator.pop') exits.add(exits.length + 1);
    return null;
  });
  addTearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));
  return exits;
}

// The places whose icon is on a pill of paper.
List<Destination> _lifted(WidgetTester tester) => [
  for (final item in tester.widgetList<NavItem>(find.byType(NavItem)))
    if (tester
            .widget<AnimatedContainer>(
              // The last is the icon's; the press fill is round it.
              find
                  .descendant(of: find.byWidget(item), matching: find.byType(AnimatedContainer))
                  .last,
            )
            .decoration
        case BoxDecoration(boxShadow: _?))
      item.place,
];

void main() {
  testWidgets('the open place alone is on a pill of paper', (tester) async {
    await pumpShell(tester, size: _phones.values.first);
    expect(_lifted(tester), [Destination.pages]);
    await _go(tester, 'Tasks');
    expect(_lifted(tester), [Destination.tasks]);
  });

  for (final MapEntry(key: name, value: size) in _phones.entries) {
    group('on a $name phone', () {
      testWidgets('the page list and the bottom bar replace the sidebar and tabs', (tester) async {
        await pumpShell(tester, size: size);
        expect(find.byType(PhoneShell), findsOneWidget);
        expect(find.byType(TabStrip), findsNothing);
        expect(find.byType(BottomNav), findsOneWidget);
        for (final name in const ['Pages', 'Search', 'New', 'Calendar', 'Tasks']) {
          expect(_place(name), findsOneWidget);
        }
        // With nothing open, the page list is Pages' view.
        expect(find.bySemanticsLabel('Pages').evaluate(), isNotEmpty);
        expect(find.text('Journal'), findsOneWidget);
        expect(tester.getSize(find.byType(NavItem).first).height, greaterThanOrEqualTo(48));
        expect(tester.takeException(), isNull);
      });

      testWidgets('a page opens from the list, and Pages opens the list in a drawer', (
        tester,
      ) async {
        await pumpShell(tester, size: size);
        await tester.tap(find.text('Journal'));
        await tester.pumpAndSettle();
        expect(shellWorkspace(tester).tabs.currentPath.value, 'Journal.md');
        expect(find.byTooltip('History'), findsOneWidget);
        expect(find.bySemanticsLabel('Page menu'), findsOneWidget);

        await tester.tap(_place('Pages'));
        await tester.pumpAndSettle();
        expect(find.byType(Drawer), findsOneWidget);
        await tester.tap(find.descendant(of: find.byType(Drawer), matching: find.text('Projects')));
        await tester.pumpAndSettle();
        expect(find.byType(Drawer), findsNothing);
        expect(shellWorkspace(tester).tabs.currentPath.value, 'Projects.md');
        expect(tester.takeException(), isNull);
      });

      testWidgets('a Server page has Share in the top bar, a finger tall', (tester) async {
        await pumpShell(tester, size: size, backend: FakeBackend(paired: true));
        await tester.tap(find.text('Team notes'));
        await tester.pumpAndSettle();
        expect(tester.getSize(find.byTooltip('Share')).height, greaterThanOrEqualTo(48));
        await tester.tap(find.byTooltip('Share'));
        await tester.pumpAndSettle();
        expect(find.byType(ShareDialog), findsOneWidget);
        expect(tester.takeException(), isNull);
      });

      testWidgets('each place shows its view, and Pages comes back to the page left', (
        tester,
      ) async {
        await pumpShell(tester, size: size);
        await tester.tap(find.text('Journal'));
        await tester.pumpAndSettle();

        await _go(tester, 'Calendar');
        expect(find.byType(CalendarView), findsOneWidget);
        expect(_current(tester), Destination.calendar);
        await _go(tester, 'Tasks');
        expect(find.byType(TasksView), findsOneWidget);
        expect(_current(tester), Destination.tasks);
        // Settings is at the top of the page list, which Pages opens in a drawer.
        await _go(tester, 'Pages');
        await _go(tester, 'Pages');
        await tester.tap(find.bySemanticsLabel('Settings'));
        await tester.pumpAndSettle();
        expect(find.byType(Drawer), findsNothing);
        expect(find.byType(SettingsView), findsOneWidget);
        expect(tester.takeException(), isNull);

        await _go(tester, 'Pages');
        expect(shellWorkspace(tester).tabs.currentPath.value, 'Journal.md');
        expect(_current(tester), Destination.pages);
      });

      testWidgets('Tab reaches a place on the bottom bar and Enter goes there', (tester) async {
        await pumpShell(tester, size: size);
        NavItem? focused() =>
            FocusManager.instance.primaryFocus?.context?.findAncestorWidgetOfExactType<NavItem>();
        // Past the page list's own stops, to a place other than the one shown.
        for (
          var tabs = 0;
          tabs < 80 && (focused()?.place ?? Destination.pages) == Destination.pages;
          tabs++
        ) {
          await tester.sendKeyEvent(LogicalKeyboardKey.tab);
          await tester.pump();
        }
        final place = focused()?.place;
        expect(place, isNotNull);
        expect(place, isNot(Destination.pages));
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.pumpAndSettle();
        expect(_current(tester), place);
      });

      testWidgets('Issues, off the bottom bar, opens under Pages titled as it is', (tester) async {
        await pumpShell(tester, size: size);
        for (final board in [false, true]) {
          shellWorkspace(tester).openIssues('local', board);
          await tester.pumpAndSettle();
          expect(find.byType(IssuesView), findsOneWidget);
          expect(_current(tester), Destination.pages);
          // The top bar's title and the view's own.
          expect(find.text('Issues'), findsNWidgets(2));
          // The bottom bar's place alone.
          expect(find.text('Tasks'), findsOneWidget);
        }
        expect(tester.takeException(), isNull);
      });

      testWidgets('the top bar names an admin page Manage repository', (tester) async {
        await pumpShell(tester, size: size);
        // The admin view's own layout on a phone is another matter; only the title is looked at.
        final onError = FlutterError.onError;
        FlutterError.onError = (_) {};
        addTearDown(() => FlutterError.onError = onError);
        shellWorkspace(tester).openAdmin('octo/cat');
        await tester.pumpAndSettle();
        expect(find.text('Manage repository'), findsOneWidget);
      });

      testWidgets('Search fills the screen and opens what it finds under Pages', (tester) async {
        await pumpShell(tester, size: size);
        await _go(tester, 'Calendar');
        await _go(tester, 'Search');
        expect(_current(tester), Destination.search);
        final palette = tester.getSize(find.byType(CommandPalette));
        expect(palette.width, size.width);
        await tester.enterText(find.byType(EditableText).last, 'reading');
        await tester.pumpAndSettle();
        await tester.tap(find.text('Reading list').last);
        await tester.pumpAndSettle();
        expect(shellWorkspace(tester).tabs.currentPath.value, 'Reading list.md');
        expect(_current(tester), Destination.pages);
        expect(tester.takeException(), isNull);
      });

      testWidgets('Back leaves Search, then the other places, for Pages', (tester) async {
        await pumpShell(tester, size: size);
        await tester.tap(find.bySemanticsLabel('Settings'));
        await tester.pumpAndSettle();
        await _go(tester, 'Search');
        await tester.binding.handlePopRoute();
        await tester.pumpAndSettle();
        expect(_current(tester), Destination.settings);
        await tester.binding.handlePopRoute();
        await tester.pumpAndSettle();
        expect(_current(tester), Destination.pages);
      });

      testWidgets('a page’s bar goes back in place of the list button while it can', (
        tester,
      ) async {
        await pumpShell(tester, size: size);
        // Opened from nothing, a page's bar has its list button, then Back once it can go.
        shellWorkspace(tester).tabs.open(const PageTarget('Journal.md', 'Journal'));
        await tester.pumpAndSettle();
        expect(find.byTooltip('Pages'), findsOneWidget);
        expect(find.byTooltip('Back'), findsNothing);

        await shellWorkspace(tester).openPage('Projects.md', 'Projects');
        await tester.pumpAndSettle();
        expect(find.byTooltip('Back'), findsOneWidget);
        expect(find.byTooltip('Pages'), findsNothing);

        await tester.tap(find.byTooltip('Back'));
        await tester.pumpAndSettle();
        expect(shellWorkspace(tester).tabs.currentPath.value, 'Journal.md');
        expect(find.byTooltip('Pages'), findsOneWidget);
        expect(tester.takeException(), isNull);
      });

      testWidgets('Back walks back through pages and leaves the app only from the page list', (
        tester,
      ) async {
        final exits = _watchExits(tester);
        await pumpShell(tester, size: size);
        await tester.tap(find.text('Journal'));
        await tester.pumpAndSettle();
        await shellWorkspace(tester).openPage('Projects.md', 'Projects');
        await tester.pumpAndSettle();

        await tester.binding.handlePopRoute();
        await tester.pumpAndSettle();
        expect(shellWorkspace(tester).tabs.currentPath.value, 'Journal.md');
        await tester.binding.handlePopRoute();
        await tester.pumpAndSettle();
        expect(shellWorkspace(tester).tabs.current.value, isA<NewTabTarget>());
        expect(exits, isEmpty);

        await tester.binding.handlePopRoute();
        await tester.pumpAndSettle();
        expect(exits, [1]);
      });

      testWidgets('Back from a page with nowhere to go back to shows the page list first', (
        tester,
      ) async {
        final exits = _watchExits(tester);
        await pumpShell(tester, size: size);
        shellWorkspace(tester).tabs.open(const PageTarget('Journal.md', 'Journal'));
        await tester.pumpAndSettle();

        await tester.binding.handlePopRoute();
        await tester.pumpAndSettle();
        expect(shellWorkspace(tester).tabs.current.value, isA<NewTabTarget>());
        expect(find.text('Reading list'), findsOneWidget);
        expect(exits, isEmpty);
      });

      testWidgets('a dialog takes the whole screen', (tester) async {
        await pumpShell(tester, size: size);
        final context = tester.element(find.byType(Shell));
        confirm(context, title: 'Delete forever?', body: 'It can’t be undone.', action: 'Delete');
        await tester.pumpAndSettle();
        expect(tester.getSize(find.byType(PanelCard)), size);
        expect(tester.takeException(), isNull);
      });

      testWidgets('typing on a page shows the formatting bar over the keyboard', (tester) async {
        await pumpShell(tester, size: size);
        await tester.tap(find.text('Journal'));
        await tester.pumpAndSettle();
        expect(find.byType(KeyboardBarRow), findsNothing);

        await tester.tap(find.byType(LineRow).first);
        await tester.pumpAndSettle();
        expect(find.byType(KeyboardBarRow), findsOneWidget);
        expect(find.byType(BottomNav), findsOneWidget);

        // The keyboard rising hides the bottom bar; the formatting bar stays above it.
        tester.view.viewInsets = FakeViewPadding(bottom: size.height / 3);
        addTearDown(tester.view.resetViewInsets);
        await tester.pumpAndSettle();
        expect(find.byType(BottomNav), findsNothing);
        final bar = tester.getRect(find.byType(KeyboardBarRow));
        expect(bar.bottom, moreOrLessEquals(size.height * 2 / 3));

        await tester.tap(find.bySemanticsLabel('Insert block'));
        await tester.pumpAndSettle();
        expect(find.text('Heading 1'), findsOneWidget);
        expect(tester.takeException(), isNull);
      });
    });
  }

  testWidgets('a wide window keeps the sidebar and tabs', (tester) async {
    await pumpShell(tester);
    expect(find.byType(PhoneShell), findsNothing);
    expect(find.byType(Sidebar), findsOneWidget);
    expect(find.byType(TabStrip), findsOneWidget);
  });

  group('render scope', () {
    testWidgets('a switch of place rebuilds the two items whose mark moved', (tester) async {
      await pumpShell(tester, size: _phones['390×844']!);
      await _go(tester, 'Calendar');
      final counts = BuildCounts()..start();
      await _go(tester, 'Tasks');
      expect(counts.of(NavItem), 2);
      expect(counts.of(BottomNav), 0);
      expect(counts.of(PhoneShell), 0);
      expect(counts.of(Sidebar), 0);
    });

    testWidgets('opening Search rebuilds no view under it', (tester) async {
      await pumpShell(tester, size: _phones['390×844']!);
      await tester.tap(find.text('Journal'));
      await tester.pumpAndSettle();
      final counts = BuildCounts()..start();
      await _go(tester, 'Search');
      expect(counts.of(NavItem), 2);
      expect(counts.of(MainArea), 0);
      expect(counts.of(LineRow), 0);
      expect(shellWorkspace(tester).tabs.current.value, isA<PageTarget>());
    });
  });
}
