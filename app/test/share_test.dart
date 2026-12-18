// The Share dialog on a Server page: invites from the picker or by email (a guest), levels and
// removal, public links shown once and copied from what the device kept, revoking after a
// confirm, the move preview, and what opening the dialog redraws.
import 'package:cortexmd/src/ui/kit/app_checkbox.dart';
import 'package:cortexmd/src/rust/api/sharing.dart';
import 'package:cortexmd/src/state/share_state.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/share/share_dialog.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Future<void> _openShare(WidgetTester tester) async {
  await tester.tap(find.text('Team notes'));
  await tester.pumpAndSettle();
  await tester.tap(find.bySemanticsLabel('Page menu'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('Share…'));
  await tester.pumpAndSettle();
}

Finder _inDialog(Finder matching) =>
    find.descendant(of: find.byType(ShareDialog), matching: matching);

void main() {
  test('the move preview names who loses and gains access and the links that stop', () {
    expect(impactWords(const AccessImpact(losing: [], gaining: [], links: 0)), isNull);
    expect(
      impactWords(const AccessImpact(losing: ['Alice', 'Bob', 'Cy'], gaining: ['Dee'], links: 1)),
      'Alice, Bob and Cy will lose access. Dee will gain access. '
      'Its public link will stop working.',
    );
  });

  testWidgets('a Local page has no Share in its menu', (tester) async {
    await pumpShell(tester, backend: FakeBackend(paired: true));
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    expect(find.text('Share…'), findsNothing);
    expect(find.text('Layout'), findsOneWidget);
  });

  testWidgets('a Server page has Share beside History, which opens the dialog', (tester) async {
    await pumpShell(tester, backend: FakeBackend(paired: true));
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    expect(find.text('Share'), findsNothing);

    await tester.tap(find.text('Team notes'));
    await tester.pumpAndSettle();
    final share = find.widgetWithText(Pressable, 'Share');
    final history = find.widgetWithText(Pressable, 'History');
    expect(tester.getTopLeft(share).dx, greaterThan(tester.getTopLeft(history).dx));
    await tester.tap(share);
    await tester.pumpAndSettle();
    expect(find.byType(ShareDialog), findsOneWidget);
  });

  testWidgets('Copy link makes the default link and copies it, once', (tester) async {
    final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
    final copied = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (
      call,
    ) async {
      if (call.method == 'Clipboard.setData') {
        copied.add((call.arguments as Map)['text'] as String);
      }
      return null;
    });
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    await tester.tap(find.text('Team notes'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Share'));
    await tester.pumpAndSettle();

    await tester.ensureVisible(find.text('Copy link'));
    await tester.tap(find.text('Copy link'));
    await tester.pumpAndSettle();

    final made = backend.links['server:Team notes.md']!.single;
    expect(
      [made.level, made.scope, made.password, made.expiresAt],
      ['read', 'anyone', false, null],
    );
    expect(copied, ['https://cortex.example.com/s/team-notes-link-1']);
    expect(find.text('Copied the link. Anyone who has it can read this page.'), findsWidgets);
    // With a link made, the button gives way to the link's own Copy.
    expect(find.text('Copy link'), findsNothing);
  });

  testWidgets('a person picked from the list is invited, and their level changes', (tester) async {
    final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
    await _openShare(tester);
    expect(find.text('Only you can open this page.'), findsOneWidget);

    await tester.enterText(_inDialog(find.byType(TextField)), 'grace');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Grace Hopper'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Invite'));
    await tester.pumpAndSettle();

    expect(backend.shares['server:Team notes.md']!.single.user, 'grace');
    expect(find.text('Can view'), findsNWidgets(2));

    await tester.tap(find.text('Can view').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Can edit'));
    await tester.pumpAndSettle();
    expect(backend.shares['server:Team notes.md']!.single.level, 'edit');
  });

  testWidgets('a new email becomes a guest, with an invite link to send when none was emailed', (
    tester,
  ) async {
    final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
    await _openShare(tester);

    await tester.enterText(_inDialog(find.byType(TextField)), 'bo@example.org');
    await tester.pumpAndSettle();
    expect(find.text('Invite bo@example.org'), findsOneWidget);
    await tester.tap(find.text('Invite bo@example.org'));
    await tester.pumpAndSettle();

    expect(backend.shares['server:Team notes.md']!.single.guest, isTrue);
    expect(find.text('Guest'), findsOneWidget);
    expect(find.text('cortexmd://join?code=GUEST-1'), findsOneWidget);
  });

  group('removing a person', () {
    const alan = DirectAccess(
      user: 'alan',
      name: 'Alan',
      email: 'alan@example.com',
      level: 'edit',
      guest: false,
    );

    Future<FakeBackend> openWith(WidgetTester tester, DirectAccess person) async {
      final backend = FakeBackend(paired: true);
      backend.shares['server:Team notes.md'] = [person];
      await pumpShell(tester, backend: backend);
      await _openShare(tester);
      await tester.tap(find.text(levelName(inviteLevels, person.level)).last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Remove'));
      await tester.pumpAndSettle();
      return backend;
    }

    testWidgets('goes at once, and Undo shares the page with them at the same level', (
      tester,
    ) async {
      final backend = await openWith(tester, alan);
      expect(find.text('Remove Alan?'), findsNothing);
      expect(backend.shares['server:Team notes.md'], isEmpty);
      // The notice shows once, above the dialog's backdrop.
      expect(find.text('Removed Alan from this page.'), findsOneWidget);
      expect(find.text('Only you can open this page.'), findsOneWidget);

      await tester.tap(find.text('Undo'));
      await tester.pumpAndSettle();
      expect(backend.shares['server:Team notes.md']!.single.user, 'alan');
      expect(backend.shares['server:Team notes.md']!.single.level, 'edit');
      expect(find.text('Can edit'), findsOneWidget);
      expect(find.text('Removed Alan from this page.'), findsNothing);
    });

    testWidgets('can still be undone after the dialog is closed', (tester) async {
      final backend = await openWith(tester, alan);
      await tester.tap(_inDialog(find.byIcon(Icons.close)).first);
      await tester.pumpAndSettle();
      expect(find.byType(ShareDialog), findsNothing);

      await tester.tap(find.text('Undo'));
      await tester.pumpAndSettle();
      expect(backend.shares['server:Team notes.md']!.single.level, 'edit');
      expect(tester.takeException(), isNull);
    });

    testWidgets('shows in a dialog reopened since, as well as in the page', (tester) async {
      final backend = await openWith(tester, alan);
      await tester.tap(_inDialog(find.byIcon(Icons.close)).first);
      await tester.pumpAndSettle();
      await tester.tap(find.bySemanticsLabel('Page menu'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Share…'));
      await tester.pumpAndSettle();
      expect(_inDialog(find.text('Only you can open this page.')), findsOneWidget);

      await tester.tap(find.text('Undo'));
      await tester.pumpAndSettle();
      expect(backend.shares['server:Team notes.md']!.single.user, 'alan');
      expect(_inDialog(find.text('Can edit')), findsOneWidget);
      expect(_inDialog(find.text('Only you can open this page.')), findsNothing);
    });

    testWidgets('names a person who has no name by their email', (tester) async {
      await openWith(
        tester,
        const DirectAccess(
          user: 'bo',
          name: '',
          email: 'bo@example.org',
          level: 'view',
          guest: true,
        ),
      );

      expect(find.text('Removed bo@example.org from this page.'), findsWidgets);
    });
  });

  group('the people suggestions', () {
    testWidgets('Down and Up move through them, and Enter takes the one chosen', (tester) async {
      final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
      await _openShare(tester);
      final field = _inDialog(find.byType(TextField));

      // Both names have an a: Grace Hopper first, then Alan Turing.
      await tester.enterText(field, 'a');
      await tester.pumpAndSettle();
      Finder row(String name) =>
          find.ancestor(of: find.text(name), matching: find.byType(Pressable));
      bool selected(String name) => tester.widget<Pressable>(row(name).first).selected;
      expect([selected('Grace Hopper'), selected('Alan Turing')], [false, false]);

      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pump();
      expect([selected('Grace Hopper'), selected('Alan Turing')], [true, false]);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pump();
      expect([selected('Grace Hopper'), selected('Alan Turing')], [false, true]);
      // Past the last it comes round to the first, and Up goes back the other way.
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pump();
      expect(selected('Grace Hopper'), isTrue);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
      await tester.pump();
      expect(selected('Alan Turing'), isTrue);

      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(tester.widget<TextField>(field).controller!.text, 'Alan Turing');
      expect(backend.shares, isEmpty);

      await tester.tap(find.text('Invite'));
      await tester.pumpAndSettle();
      expect(backend.shares['server:Team notes.md']!.single.user, 'alan');
    });

    testWidgets('Enter with none chosen invites what was typed', (tester) async {
      final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
      await _openShare(tester);
      await tester.enterText(_inDialog(find.byType(TextField)), 'bo@example.org');
      await tester.pumpAndSettle();

      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();

      expect(backend.shares['server:Team notes.md']!.single.guest, isTrue);
    });

    testWidgets('they are one named list, each row saying whether it is chosen', (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpShell(tester, backend: FakeBackend(paired: true));
      await _openShare(tester);
      await tester.enterText(_inDialog(find.byType(TextField)), 'grace');
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pump();

      expect(find.bySemanticsLabel('Suggestions'), findsOneWidget);
      expect(
        tester.getSemantics(
          find.ancestor(of: find.text('Grace Hopper'), matching: find.byType(Pressable)),
        ),
        isSemantics(isSelected: true, isButton: true),
      );
      semantics.dispose();
    });
  });

  testWidgets('a level button says whether its menu is open, and shows no triangle', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await pumpShell(tester, backend: FakeBackend(paired: true));
    await _openShare(tester);
    final level = find.widgetWithText(LabelButton, 'Can view');

    expect(find.textContaining('▾'), findsNothing);
    expect(find.descendant(of: level, matching: find.byIcon(Icons.expand_more)), findsOneWidget);
    expect(
      tester.getSemantics(level),
      isSemantics(isButton: true, hasExpandedState: true, isExpanded: false),
    );

    await tester.tap(level);
    await tester.pump();
    expect(tester.widget<LabelButton>(level).expanded, isTrue);
    await tester.tap(find.text('Can edit'));
    await tester.pumpAndSettle();
    expect(
      tester.widget<LabelButton>(find.widgetWithText(LabelButton, 'Can edit')).expanded,
      isFalse,
    );
    semantics.dispose();
  });

  group('a link’s preview', () {
    Future<void> openLinkSettings(WidgetTester tester) async {
      await tester.tap(find.text('New link'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Make link'));
      await tester.tap(find.text('Make link'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(_inDialog(find.text('Settings')));
      await tester.tap(_inDialog(find.text('Settings')));
      await tester.pumpAndSettle();
    }

    final label = find.textContaining('Show preview');

    testWidgets('is switched by tapping its words as well as the box', (tester) async {
      final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
      await _openShare(tester);
      await openLinkSettings(tester);
      await tester.ensureVisible(label);
      expect(tester.widget<AppCheckboxRow>(find.byType(AppCheckboxRow)).value, isFalse);

      await tester.tap(label);
      await tester.pumpAndSettle();
      expect(backend.links['server:Team notes.md']!.single.showPreview, isTrue);
      expect(tester.widget<AppCheckboxRow>(find.byType(AppCheckboxRow)).value, isTrue);

      await tester.tap(find.byType(AppCheckboxRow));
      await tester.pumpAndSettle();
      expect(backend.links['server:Team notes.md']!.single.showPreview, isFalse);
    });

    testWidgets('is one control for screen readers, saying whether it is on', (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpShell(tester, backend: FakeBackend(paired: true));
      await _openShare(tester);
      await openLinkSettings(tester);
      await tester.ensureVisible(label);

      final row = find.bySemanticsLabel(RegExp('^Show preview'));
      expect(row, findsOneWidget);
      expect(
        tester.getSemantics(row),
        isSemantics(isButton: true, hasCheckedState: true, isChecked: false),
      );
      await tester.tap(label);
      await tester.pumpAndSettle();
      expect(
        tester.getSemantics(find.bySemanticsLabel(RegExp('^Show preview'))),
        isSemantics(isButton: true, hasCheckedState: true, isChecked: true),
      );
      semantics.dispose();
    });
  });

  group('a link choice', () {
    Future<void> pumpChoice(WidgetTester tester, Size size) async {
      tester.view
        ..physicalSize = size
        ..devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: LinkChoice<String>(
              label: 'Link level',
              values: const [('read', 'Read only'), ('write', 'Can edit')],
              chosen: 'read',
              onChosen: (_) {},
            ),
          ),
        ),
      );
    }

    testWidgets('puts its name above the button on a phone', (tester) async {
      await pumpChoice(tester, const Size(390, 844));
      expect(
        tester.getTopLeft(find.text('Read only')).dy,
        greaterThan(tester.getBottomLeft(find.text('Link level')).dy),
      );
    });

    testWidgets('keeps its name in a fixed column beside the button on a computer', (tester) async {
      await pumpChoice(tester, const Size(1440, 900));
      expect(
        tester.getCenter(find.text('Link level')).dy,
        closeTo(tester.getCenter(find.text('Read only')).dy, 1),
      );
      expect(
        tester.getTopLeft(find.byType(LabelButton)).dx -
            tester.getTopLeft(find.text('Link level')).dx,
        150,
      );
    });
  });

  testWidgets('a new link shows its address once; Copy then uses the kept one', (tester) async {
    final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
    final copied = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (
      call,
    ) async {
      if (call.method == 'Clipboard.setData') {
        copied.add((call.arguments as Map)['text'] as String);
      }
      return null;
    });
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    await _openShare(tester);

    await tester.tap(find.text('New link'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Read only'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Read and comment'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Never'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('7 days'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Make link'));
    await tester.tap(find.text('Make link'));
    await tester.pumpAndSettle();

    const url = 'https://cortex.example.com/s/team-notes-link-1';
    expect(find.text(url), findsOneWidget);
    expect(backend.links['server:Team notes.md']!.single.level, 'comment');
    expect(backend.links['server:Team notes.md']!.single.expiresAt, isNotNull);

    // Closed and opened again, the address is gone; Copy asks the device for it.
    await tester.tap(_inDialog(find.byIcon(Icons.close)));
    await tester.pumpAndSettle();
    expect(find.byType(ShareDialog), findsNothing);
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Share…'));
    await tester.pumpAndSettle();
    expect(find.text(url), findsNothing);
    await tester.tap(_inDialog(find.text('Copy')));
    await tester.pumpAndSettle();
    expect(copied, ['https://cortex.example.com/s/team-notes-link-1']);
  });

  testWidgets('Revoke asks first, then the link goes', (tester) async {
    final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
    await _openShare(tester);
    await tester.tap(find.text('New link'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Make link'));
    await tester.tap(find.text('Make link'));
    await tester.pumpAndSettle();

    await tester.ensureVisible(_inDialog(find.text('Settings')));
    await tester.tap(_inDialog(find.text('Settings')));
    await tester.pumpAndSettle();
    await tester.ensureVisible(_inDialog(find.text('Revoke')));
    await tester.tap(_inDialog(find.text('Revoke')));
    await tester.pumpAndSettle();
    expect(find.text('Revoke this link?'), findsOneWidget);
    await tester.tap(find.text('Revoke').last);
    await tester.pumpAndSettle();

    expect(backend.links['server:Team notes.md'], isEmpty);
    expect(find.textContaining('cortex.example.com/s/'), findsNothing);
  });

  testWidgets('without public links on the server the dialog says why', (tester) async {
    await pumpShell(tester, backend: FakeBackend(paired: true)..linksAvailable = false);
    await _openShare(tester);
    expect(find.textContaining('Public links need your server reachable'), findsOneWidget);
    expect(find.text('New link'), findsNothing);
  });

  testWidgets('moving a shared page to Local asks first, naming who loses access', (tester) async {
    final backend = FakeBackend(paired: true)
      ..impact = const AccessImpact(losing: ['Grace Hopper'], gaining: [], links: 2);
    await pumpShell(tester, backend: backend);
    final workspace = shellWorkspace(tester);

    final moving = workspace.movePage('server:Roadmap.md', side: 'local');
    await tester.pumpAndSettle();
    expect(
      find.text('Grace Hopper will lose access. Its 2 public links will stop working.'),
      findsOneWidget,
    );
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    await moving;

    expect(backend.pages['server']!.containsKey('server:Roadmap.md'), isTrue);
  });

  testWidgets('opening the dialog redraws neither the sidebar, the tabs nor the page', (
    tester,
  ) async {
    await pumpShell(tester, backend: FakeBackend(paired: true));
    await tester.tap(find.text('Team notes'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();

    final counts = BuildCounts()..start();
    await tester.tap(find.text('Share…'));
    await tester.pumpAndSettle();
    counts.stop();

    expect(find.byType(ShareDialog), findsOneWidget);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(TabStrip), 0);
    expect(counts.of(MainArea), 0);
  });
}
