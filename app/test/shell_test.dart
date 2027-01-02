// The shell end to end over an in-memory app-core.
import 'package:cortexmd/src/core/device_store.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/ui/kit/choice_strip.dart';
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:cortexmd/src/ui/settings/server_sign_in.dart';
import 'package:cortexmd/src/ui/settings/settings_parts.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Future<void> press(WidgetTester tester, LogicalKeyboardKey key, {bool shift = false}) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
  await tester.sendKeyEvent(key);
  if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pumpAndSettle();
}

Future<void> openPalette(WidgetTester tester) => press(tester, LogicalKeyboardKey.keyK);

Finder sidebarRow(String title) =>
    find.descendant(of: find.byType(RowBody), matching: find.text(title));

// The text field under the label `label` in Settings.
Finder field(String label) => find.descendant(
  of: find.ancestor(of: find.text(label), matching: find.byType(SettingsField)),
  matching: find.byType(TextField),
);

Future<void> drag(WidgetTester tester, Finder from, Finder to) async {
  final gesture = await tester.startGesture(tester.getCenter(from));
  await gesture.moveBy(const Offset(0, 4));
  await tester.pump();
  await gesture.moveTo(tester.getCenter(to));
  await tester.pump();
  await gesture.up();
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('opens a page from the sidebar with its title and body', (tester) async {
    await pumpShell(tester);
    expect(find.text('New tab'), findsWidgets);

    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();

    expect(find.text('Body of Journal.'), findsOneWidget);
    expect(find.text('Journal'), findsNWidgets(3));
  });

  testWidgets('Search in the sidebar opens the search panel', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.descendant(of: find.byType(Sidebar), matching: find.text('Search')));
    await tester.pumpAndSettle();

    expect(find.byType(CommandPalette), findsOneWidget);
  });

  testWidgets('the palette finds a page and Enter opens it', (tester) async {
    await pumpShell(tester);
    await openPalette(tester);
    await tester.enterText(find.byType(CommandPalette), 'reading');
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(find.byType(CommandPalette), findsNothing);
    expect(find.text('Body of Reading list.'), findsOneWidget);
  });

  testWidgets('the palette lists recent pages and runs commands', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Reading list'));
    await tester.pumpAndSettle();

    await openPalette(tester);
    final palette = find.byType(CommandPalette);
    expect(find.descendant(of: palette, matching: find.text('Journal')), findsOneWidget);
    expect(find.descendant(of: palette, matching: find.text('Recent')), findsOneWidget);

    await tester.enterText(palette, 'settings');
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(find.text('Appearance'), findsOneWidget);
  });

  testWidgets('the palette says when nothing matches, and Esc closes it', (tester) async {
    await pumpShell(tester);
    await openPalette(tester);
    await tester.enterText(find.byType(CommandPalette), 'zebra');
    await tester.pumpAndSettle();
    expect(find.text('No pages match “zebra”.'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(CommandPalette), findsNothing);
  });

  testWidgets('New page adds an Untitled page and opens it, the cursor in its title', (
    tester,
  ) async {
    final backend = await pumpShell(tester);
    await tester.tap(
      find.descendant(of: find.byType(Sidebar), matching: find.bySemanticsLabel('New page')),
    );
    await tester.pumpAndSettle();

    expect(backend.created, 1);
    // The sidebar row, the tab, the title field and its hidden hint.
    expect(find.text('Untitled'), findsNWidgets(4));
    final title = find.byWidgetPredicate(
      (widget) => widget is EditableText && widget.controller.text == 'Untitled',
    );
    expect(title, findsOneWidget);
    // Ready to type: focused, with the name selected.
    final field = tester.widget<EditableText>(title);
    expect(field.focusNode.hasFocus, isTrue);
    expect(field.controller.selection, const TextSelection(baseOffset: 0, extentOffset: 8));
  });

  testWidgets('Bin and Settings open in their own tabs', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.text('Bin'));
    await tester.pumpAndSettle();
    expect(find.text('The Bin is empty. Deleted pages wait here for 30 days.'), findsOneWidget);

    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();
    expect(find.text('Appearance'), findsOneWidget);
    await tester.scrollUntilVisible(
      find.text('CortexMD 0.0.0-test'),
      400,
      scrollable: find
          .descendant(of: find.byType(MainArea), matching: find.byType(Scrollable))
          .first,
    );
    expect(find.text('CortexMD 0.0.0-test'), findsOneWidget);
    // The foot button and the Bin tab, beside the Settings tab.
    expect(find.text('Bin'), findsNWidgets(2));
  });

  testWidgets('Ctrl+W closes the tab, and Ctrl+Shift+T brings it back', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    await press(tester, LogicalKeyboardKey.keyW);

    expect(find.text('Body of Journal.'), findsNothing);
    expect(find.text('New tab'), findsWidgets);

    await press(tester, LogicalKeyboardKey.keyT, shift: true);
    expect(find.text('Body of Journal.'), findsOneWidget);
  });

  testWidgets('a palette result shows the pages holding it', (tester) async {
    await pumpShell(tester);
    await press(tester, LogicalKeyboardKey.keyK);
    await tester.enterText(find.byType(TextField).last, 'native');
    await tester.pumpAndSettle();
    final palette = find.byType(CommandPalette);
    expect(find.descendant(of: palette, matching: find.text('Native app')), findsOneWidget);
    expect(find.descendant(of: palette, matching: find.text('Projects')), findsOneWidget);
  });

  testWidgets('Ctrl+1 to 8 show that tab, Ctrl+9 the last', (tester) async {
    await pumpShell(tester);
    final tabs = shellWorkspace(tester).tabs;
    for (final title in ['Journal', 'Projects', 'Reading list']) {
      await tester.tap(sidebarRow(title));
      await tester.pumpAndSettle();
      await press(tester, LogicalKeyboardKey.keyT);
    }
    await press(tester, LogicalKeyboardKey.keyW);

    await press(tester, LogicalKeyboardKey.digit1);
    expect(tabs.currentPath.value, 'Journal.md');
    await press(tester, LogicalKeyboardKey.digit9);
    expect(tabs.currentPath.value, 'Reading list.md');
    await press(tester, LogicalKeyboardKey.digit2);
    expect(tabs.currentPath.value, 'Projects.md');
    // No fourth tab: nothing changes.
    await press(tester, LogicalKeyboardKey.digit4);
    expect(tabs.currentPath.value, 'Projects.md');
  });

  testDesktop('a page dragged onto another moves inside it, and Undo moves it back', (
    tester,
  ) async {
    final backend = await pumpShell(tester);
    await drag(tester, sidebarRow('Journal'), sidebarRow('Reading list'));

    expect(backend.pages['local'], contains('Reading list/Journal.md'));
    expect(find.text('Moved Journal inside Reading list.'), findsOneWidget);

    await tester.tap(find.text('Undo'));
    await tester.pumpAndSettle();
    expect(backend.pages['local'], contains('Journal.md'));
    expect(find.text('Moved Journal back.'), findsOneWidget);
  });

  testDesktop('with a server, sections fold and a page drags across to Server', (tester) async {
    final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
    expect(find.text('Synced'), findsOneWidget);
    expect(find.text('This device'), findsOneWidget);
    expect(find.text('Spaces hold pages you work on with others.'), findsOneWidget);

    await tester.tap(find.bySemanticsLabel('Fold Synced'));
    await tester.pumpAndSettle();
    expect(sidebarRow('Roadmap'), findsNothing);
    await tester.tap(find.bySemanticsLabel('Unfold Synced'));
    await tester.pumpAndSettle();

    await drag(tester, sidebarRow('Journal'), find.text('Synced'));
    expect(backend.pages['server'], contains('server:Journal.md'));
    expect(find.text('Moved Journal to Synced.'), findsOneWidget);

    await tester.tap(find.text('Undo'));
    await tester.pumpAndSettle();
    expect(backend.pages['local'], contains('Journal.md'));
    expect(backend.pages['server'], isNot(contains('server:Journal.md')));
  });

  testDesktop('a tab dragged onto another takes its place', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    await press(tester, LogicalKeyboardKey.keyT);
    await tester.tap(find.text('Reading list'));
    await tester.pumpAndSettle();

    String order() =>
        [for (final face in tester.widgetList<TabFace>(find.byType(TabFace))) tabTitle(face.target)]
            .join(',');
    expect(order(), 'Journal,Reading list');

    final last = find.byType(TabFace).last;
    final first = find.byType(TabFace).first;
    final gesture = await tester.startGesture(tester.getCenter(last));
    await gesture.moveBy(const Offset(-20, 0));
    await tester.pump();
    await gesture.moveTo(tester.getTopLeft(first) + const Offset(10, 10));
    await tester.pump();
    await gesture.up();
    await tester.pumpAndSettle();
    expect(order(), 'Reading list,Journal');
  });

  testWidgets('open tabs come back on the next launch', (tester) async {
    final device = MemoryDeviceStore();
    await pumpShell(tester, backend: FakeBackend(device: device));
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();

    await tester.pumpWidget(const SizedBox());
    await pumpShell(tester, backend: FakeBackend(device: device));
    expect(find.text('Appearance'), findsOneWidget);
    expect(find.byType(TabFace), findsNWidgets(2));
  });

  testWidgets('Ctrl+\\ hides the sidebar and shows it again, kept for the next launch', (
    tester,
  ) async {
    final device = MemoryDeviceStore();
    await pumpShell(tester, backend: FakeBackend(device: device));
    expect(find.byType(Sidebar), findsOneWidget);

    await press(tester, LogicalKeyboardKey.backslash);
    expect(find.byType(Sidebar), findsNothing);
    // The tabs take the room it left, but for the desk's edge beside the sheet.
    expect(tester.getTopLeft(find.byType(TabStrip)).dx, Space.deskEdge);

    await tester.pumpWidget(const SizedBox());
    await pumpShell(tester, backend: FakeBackend(device: device));
    expect(find.byType(Sidebar), findsNothing);

    await press(tester, LogicalKeyboardKey.backslash);
    expect(find.byType(Sidebar), findsOneWidget);
  });

  testWidgets('the button before the tabs hides and shows the sidebar', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.bySemanticsLabel('Hide sidebar'));
    await tester.pumpAndSettle();
    expect(find.byType(Sidebar), findsNothing);

    await tester.tap(find.bySemanticsLabel('Show sidebar'));
    await tester.pumpAndSettle();
    expect(find.byType(Sidebar), findsOneWidget);
  });

  testWidgets('hiding the sidebar with the focus in it keeps the shortcuts working', (
    tester,
  ) async {
    await pumpShell(tester);
    Focus.of(
      tester.element(find.descendant(of: find.byType(Sidebar), matching: find.text('Tasks'))),
    ).requestFocus();
    await tester.pumpAndSettle();

    await press(tester, LogicalKeyboardKey.backslash);
    expect(find.byType(Sidebar), findsNothing);
    await press(tester, LogicalKeyboardKey.backslash);
    expect(find.byType(Sidebar), findsOneWidget);
  });

  testWidgets('a second press turns the sidebar round where it is', (tester) async {
    await pumpShell(tester);
    double left() => tester.getTopLeft(find.byType(MainArea)).dx;
    final open = left();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.backslash);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 60));
    final part = left();
    expect(part, lessThan(open));
    expect(part, greaterThan(0));
    await tester.sendKeyEvent(LogicalKeyboardKey.backslash);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();
    expect(left(), closeTo(part, 1));
    await tester.pumpAndSettle();
    expect(left(), open);
  });

  testWidgets('Ctrl+= makes the text larger, kept as Settings\' size for the next launch', (
    tester,
  ) async {
    final device = MemoryDeviceStore();
    await pumpShell(tester, backend: FakeBackend(device: device));
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    double bodyPixels() =>
        MediaQuery.textScalerOf(tester.element(find.text('Body of Journal.'))).scale(16);
    expect(bodyPixels(), 16);

    await press(tester, LogicalKeyboardKey.equal);
    expect(shellWorkspace(tester).appearance.size.value, TextSize.large);
    expect(find.text('Large text'), findsOneWidget);
    expect(bodyPixels(), 18);

    await tester.pumpWidget(const SizedBox());
    await pumpShell(tester, backend: FakeBackend(device: device));
    expect(shellWorkspace(tester).appearance.size.value, TextSize.large);
  });

  testWidgets('Ctrl++ (Shift and =) makes the text larger too', (tester) async {
    await pumpShell(tester);
    await press(tester, LogicalKeyboardKey.equal, shift: true);
    expect(shellWorkspace(tester).appearance.size.value, TextSize.large);
  });

  testWidgets('Ctrl+- makes the text smaller and stops at the smallest', (tester) async {
    await pumpShell(tester);
    final appearance = shellWorkspace(tester).appearance;

    await press(tester, LogicalKeyboardKey.minus);
    expect(appearance.size.value, TextSize.small);
    await press(tester, LogicalKeyboardKey.minus);
    expect(appearance.size.value, TextSize.small);
    expect(find.text('Small text is the smallest'), findsOneWidget);
  });

  testWidgets('Ctrl+= stops at the largest', (tester) async {
    await pumpShell(tester);
    final appearance = shellWorkspace(tester).appearance..setSize(TextSize.large);

    await press(tester, LogicalKeyboardKey.equal);
    expect(appearance.size.value, TextSize.large);
    expect(find.text('Large text is the largest'), findsOneWidget);
  });

  testWidgets('Ctrl+0 puts the text back to the default size', (tester) async {
    await pumpShell(tester);
    final appearance = shellWorkspace(tester).appearance..setSize(TextSize.small);

    await press(tester, LogicalKeyboardKey.digit0);
    expect(appearance.size.value, TextSize.medium);
    expect(find.text('Medium text'), findsOneWidget);
  });

  testWidgets('the shortcuts move the Text size choice in Settings', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();

    await press(tester, LogicalKeyboardKey.equal);
    final strip = tester.widget<ChoiceStrip<TextSize>>(find.byType(ChoiceStrip<TextSize>));
    expect(strip.chosen, TextSize.large);
  });

  testWidgets('the Bin restores a page, and deletes forever after asking', (tester) async {
    final backend = FakeBackend();
    await backend.binPage('Journal.md');
    await backend.binPage('Reading list.md');
    await pumpShell(tester, backend: backend);

    await tester.tap(find.text('Bin'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Restore').last);
    await tester.pumpAndSettle();
    expect(backend.pages['local'], contains('Journal.md'));
    expect(find.text('Restored Journal.'), findsOneWidget);
    expect(find.textContaining('then are deleted forever.'), findsOneWidget);

    await tester.tap(find.text('Delete forever…'));
    await tester.pumpAndSettle();
    expect(find.text('Delete Reading list forever?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(backend.binned['local'], hasLength(1));

    await tester.tap(find.text('Delete forever…'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete forever'));
    await tester.pumpAndSettle();
    expect(backend.binned['local'], isEmpty);
    expect(find.text('Deleted Reading list forever.'), findsOneWidget);
    expect(find.text('The Bin is empty. Deleted pages wait here for 30 days.'), findsOneWidget);
  });

  testWidgets('History lists versions and restores one', (tester) async {
    final backend = FakeBackend();
    backend.versions['Journal.md'] = [
      const PageVersion(hash: 'abc', replacedAt: 1765180800, actor: 'human'),
    ];
    await pumpShell(tester, backend: backend);
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('History'));
    await tester.pumpAndSettle();

    await tester.tap(find.text('Replaced by you'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Restore'));
    await tester.pumpAndSettle();
    expect(backend.restoredVersions, [('Journal.md', 'abc')]);
    expect(find.textContaining('Restored the version from'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Replaced by you'), findsNothing);
  });

  // The sign-in step's field labelled `label`; Peers has an Email field too.
  Finder signInField(String label) =>
      find.descendant(of: find.byType(ServerSignIn), matching: field(label));

  // Types `url` as the server's address and presses Continue.
  Future<void> continueTo(WidgetTester tester, String url) async {
    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();
    expect(find.text('Use a server'), findsNothing);
    await tester.enterText(field('Server address'), url);
    // Below Appearance's rows, out of a 900 px window.
    await tester.ensureVisible(find.text('Continue'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();
  }

  testWidgets('Settings signs in with an address, email and password', (tester) async {
    final backend = FakeBackend();
    await pumpShell(tester, backend: backend);
    await continueTo(tester, 'http://notes.example.org');
    expect(find.textContaining('Couldn’t reach the server.'), findsOneWidget);
    expect(find.text('Sign in'), findsNothing);

    await tester.enterText(field('Server address'), 'https://cortex.example.com');
    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();
    expect(find.text('Sign in to cortex.example.com'), findsOneWidget);
    expect(find.text('Forgot password?'), findsOneWidget);
    await tester.enterText(signInField('Email'), 'ada@example.com');
    final password = field('Password');
    expect(tester.widget<TextField>(password).obscureText, isTrue);
    expect(tester.widget<TextField>(password).autofillHints, [AutofillHints.password]);
    await tester.tap(find.bySemanticsLabel('Show password'));
    await tester.pump();
    expect(tester.widget<TextField>(password).obscureText, isFalse);

    await tester.enterText(password, 'wrong guess');
    await tester.ensureVisible(find.text('Sign in'));
    await tester.tap(find.text('Sign in'));
    await tester.pumpAndSettle();
    expect(
      find.text('That email and password don’t match. Check them and try again.'),
      findsOneWidget,
    );
    expect(backend.paired, isFalse);

    // Editing the address goes back to the address step.
    await tester.enterText(field('Server address'), 'https://cortex.example.co');
    await tester.pumpAndSettle();
    expect(find.text('Sign in to cortex.example.com'), findsNothing);
    await tester.enterText(field('Server address'), 'https://cortex.example.com');
    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();
    await tester.enterText(signInField('Email'), 'ada@example.com');
    await tester.enterText(field('Password'), fakePassword);
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(backend.signIns.single.$1, 'https://cortex.example.com');
    expect(backend.signIns.single.$2, 'ada@example.com');
    expect(find.text('Connected as ada'), findsOneWidget);
    expect(sidebarRow('Roadmap'), findsOneWidget);
    expect(find.text('Sign in to cortex.example.com'), findsNothing);
  });

  testWidgets('a new server offers to create its admin account', (tester) async {
    final backend = FakeBackend()..needsAdmin = true;
    await pumpShell(tester, backend: backend);
    await continueTo(tester, 'https://cortex.example.com');
    expect(find.text('Create the admin account'), findsOneWidget);
    expect(find.text('Forgot password?'), findsNothing);
    final password = field('Choose a password');
    expect(tester.widget<TextField>(password).autofillHints, [AutofillHints.newPassword]);

    await tester.enterText(field('Your name'), 'Ada');
    await tester.enterText(signInField('Email'), 'ada@example.com');
    await tester.enterText(password, 'short');
    await tester.ensureVisible(find.text('Create account'));
    await tester.tap(find.text('Create account'));
    await tester.pumpAndSettle();
    expect(find.text('Use at least 8 characters for the password.'), findsOneWidget);

    await tester.enterText(password, fakePassword);
    await tester.tap(find.text('Create account'));
    await tester.pumpAndSettle();
    expect(backend.needsAdmin, isFalse);
    expect(find.text('Connected as ada'), findsOneWidget);
  });

  testWidgets('Settings shows a new agent token once', (tester) async {
    final backend = FakeBackend(paired: true)..serverUrl = 'https://cortex.example.com';
    await pumpShell(tester, backend: backend);
    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();
    expect(find.text('Connected as ada'), findsOneWidget);
    expect(sidebarRow('Roadmap'), findsOneWidget);
    expect(find.text('ada@example.com'), findsOneWidget);
    expect(find.text('Laptop (this device)'), findsOneWidget);
    expect(find.text('Agent tokens'), findsNothing);

    // Agent tokens are under Settings → Advanced, folded until opened.
    final settings = find
        .descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable))
        .first;
    await tester.scrollUntilVisible(find.text('Advanced'), 300, scrollable: settings);
    await tester.ensureVisible(find.text('Advanced'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Advanced'));
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(find.text('Create token'), 300, scrollable: settings);
    await tester.pumpAndSettle();
    await tester.enterText(field('New token’s name'), 'Helper');
    await tester.tap(find.text('Create token'));
    await tester.pumpAndSettle();
    expect(find.text('cmd_agent_secret_token-1'), findsOneWidget);
    await tester.ensureVisible(find.text('Done'));
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    expect(find.text('cmd_agent_secret_token-1'), findsNothing);
    expect(find.text('Helper'), findsOneWidget);
  });

  testWidgets('the theme chosen in Settings applies at once', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();

    await tester.tap(find.text('Dark'));
    await tester.pumpAndSettle();
    final context = tester.element(find.text('Appearance'));
    expect(Palette.of(context), same(Palette.dark));

    await tester.tap(find.text('Light'));
    await tester.pumpAndSettle();
    expect(Palette.of(tester.element(find.text('Appearance'))), same(Palette.light));
  });
}
