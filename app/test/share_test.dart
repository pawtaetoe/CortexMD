// The Share dialog on a Server page: invites from the picker or by email (a guest), levels and
// removal, public links shown once and copied from what the device kept, revoking after a
// confirm, the move preview, and what opening the dialog redraws.
import 'package:cortexmd/src/rust/api/sharing.dart';
import 'package:cortexmd/src/state/workspace.dart';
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
    expect(find.text('Show as table'), findsOneWidget);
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
    expect(find.text('Can view ▾'), findsNWidgets(2));

    await tester.tap(find.text('Can view ▾').last);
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

  testWidgets('a removed person goes after a confirm', (tester) async {
    final backend = FakeBackend(paired: true);
    backend.shares['server:Team notes.md'] = [
      const DirectAccess(
        user: 'alan',
        name: 'Alan',
        email: 'alan@example.com',
        level: 'view',
        guest: false,
      ),
    ];
    await pumpShell(tester, backend: backend);
    await _openShare(tester);

    await tester.tap(find.text('Can view ▾').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove'));
    await tester.pumpAndSettle();
    expect(find.text('Remove Alan?'), findsOneWidget);
    await tester.tap(find.text('Remove').last);
    await tester.pumpAndSettle();

    expect(backend.shares['server:Team notes.md'], isEmpty);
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
    await tester.tap(find.text('Read only ▾'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Read and comment'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Never ▾'));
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
