// Spaces: New space, Make into a space… with its progress, the space menu's Members and
// Move back to personal, and a space's Recent changes with a diff unfolded.
import 'dart:async';
import 'dart:convert';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _team = SpaceInfo(
  slug: 'team',
  name: 'Team',
  role: 'owner',
  agents: 'read_write',
  archived: false,
  members: 2,
  repos: [],
);

FakeBackend _withTeam() => FakeBackend(paired: true)
  ..spaceList.add(_team)
  ..members['team'] = [
    const SpaceMember(
      user: 'ada',
      name: 'Ada',
      email: 'ada@example.com',
      role: 'owner',
      guest: false,
    ),
    const SpaceMember(
      user: 'grace',
      name: 'Grace',
      email: 'grace@example.com',
      role: 'editor',
      guest: false,
    ),
  ]
  ..changes['team'] = [
    const SpaceChange(
      commit: 'c1',
      at: 1765180800,
      path: 'space:team:Plans.md',
      user: 'grace',
      name: 'Grace',
      actor: 'agent',
    ),
  ];

Future<void> _spaceMenu(WidgetTester tester) async {
  await tester.tap(find.bySemanticsLabel('Team menu'));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('New space names a space and lists it under Spaces', (tester) async {
    final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
    expect(find.text('Spaces hold pages you work on with others.'), findsOneWidget);

    await tester.tap(find.bySemanticsLabel('New space'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, 'Book club');
    await tester.tap(find.text('Make space'));
    await tester.pumpAndSettle();

    expect(backend.spaceList.single.name, 'Book club');
    expect(find.text('Made the space Book club.'), findsOneWidget);
    expect(find.text('Book club'), findsWidgets);
  });

  testWidgets('Make into a space… shows its progress while pages copy', (tester) async {
    final gate = Completer<void>();
    final backend = FakeBackend(paired: true)..makeSpaceGate = gate;
    await pumpShell(tester, backend: backend);
    await tester.tap(find.text('Team notes'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Make into a space…'));
    await tester.pumpAndSettle();
    expect(find.text('Make “Team notes” into a space'), findsOneWidget);

    await tester.tap(find.text('Make space'));
    await tester.pump();
    expect(find.text('Getting the pages ready…'), findsOneWidget);
    backend.eventSink.add(
      AppEvent(name: 'make-space-progress', payload: jsonEncode({'done': 3, 'total': 8})),
    );
    await tester.pump();
    await tester.pump();
    expect(find.text('Copied 3 of 8 pages…'), findsOneWidget);
    gate.complete();
    await tester.pumpAndSettle();

    expect(backend.spaceList.single.name, 'Team notes');
    expect(find.text('Made Team notes into the space Team notes.'), findsOneWidget);
  });

  testWidgets('Members lists roles, changes one, and adds a guest by email', (tester) async {
    final backend = await pumpShell(tester, backend: _withTeam());
    await _spaceMenu(tester);
    await tester.tap(find.text('Members…'));
    await tester.pumpAndSettle();

    expect(find.text('Members of Team'), findsOneWidget);
    expect(find.text('Owner'), findsWidgets);
    // Each role menu says what it picks, then the role.
    final semantics = tester.ensureSemantics();
    expect(find.bySemanticsLabel('Role: Editor'), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp(r'’s role: Editor$')), findsOneWidget);
    semantics.dispose();
    await tester.tap(find.text('Editor').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Viewer'));
    await tester.pumpAndSettle();
    expect(backend.members['team']![1].role, 'viewer');

    await tester.enterText(find.byType(TextField).last, 'new@example.org');
    await tester.tap(find.text('Add'));
    await tester.pumpAndSettle();
    expect(backend.members['team']!.last.email, 'new@example.org');
    expect(find.text('new@example.org (guest)'), findsOneWidget);
  });

  testWidgets('Members that can’t be listed say why, and Try again lists them', (tester) async {
    final backend = await pumpShell(tester, backend: _withTeam());
    backend.memberFailures.add(
      const BridgeError(code: 'SERVER_OFFLINE', message: 'The server can’t be reached.'),
    );
    await _spaceMenu(tester);
    await tester.tap(find.text('Members…'));
    await tester.pumpAndSettle();

    expect(find.text('Couldn’t list the members. The server can’t be reached.'), findsOneWidget);
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Couldn’t list the members'), findsNothing);
    expect(find.text('Grace'), findsOneWidget);
  });

  testWidgets('a name typed while people can’t be read asks for an email instead', (tester) async {
    final backend = await pumpShell(tester, backend: _withTeam());
    backend.pickFailures.addAll(const [
      BridgeError(code: 'SERVER_OFFLINE', message: 'The server can’t be reached.'),
      BridgeError(code: 'SERVER_OFFLINE', message: 'The server can’t be reached.'),
    ]);
    await _spaceMenu(tester);
    await tester.tap(find.text('Members…'));
    await tester.pumpAndSettle();

    await tester.enterText(find.byType(TextField).last, 'Linus');
    await tester.tap(find.text('Add'));
    await tester.pumpAndSettle();
    expect(
      find.text(
        'Couldn’t look up people on the server. The server can’t be reached. '
        'Type their email address instead.',
      ),
      findsOneWidget,
    );
    expect(backend.members['team'], hasLength(2));
    // Each Add reads the people again while they can't be read.
    await tester.tap(find.text('Add'));
    await tester.pumpAndSettle();
    expect(backend.pickFailures, isEmpty);
  });

  testWidgets('Move back to personal asks first, then archives through the backend', (
    tester,
  ) async {
    await pumpShell(tester, backend: _withTeam());
    await _spaceMenu(tester);
    await tester.tap(find.text('Move back to personal…'));
    await tester.pumpAndSettle();
    expect(find.text('Move Team back to personal?'), findsOneWidget);
    await tester.tap(find.text('Move back'));
    await tester.pumpAndSettle();

    expect(find.text('Moved Team back to personal and archived the space.'), findsOneWidget);
  });

  testWidgets('the owner’s menu lists every change, in the React app’s groups', (tester) async {
    await pumpShell(tester, backend: _withTeam());
    await _spaceMenu(tester);
    for (final entry in [
      'Members…',
      'Recent changes',
      'Rename…',
      'Agents: read and write',
      'Agents: read only',
      'Agents: none',
      'Transfer ownership…',
      'Move back to personal…',
      'Delete space…',
    ]) {
      expect(find.text(entry), findsOneWidget, reason: entry);
    }
  });

  testWidgets('a member’s menu says only the owner can change the space', (tester) async {
    final backend = FakeBackend(paired: true)
      ..spaceList.add(
        const SpaceInfo(
          slug: 'team',
          name: 'Team',
          role: 'editor',
          agents: 'read_write',
          archived: false,
          members: 2,
          repos: [],
        ),
      );
    await pumpShell(tester, backend: backend);
    await _spaceMenu(tester);
    expect(find.text('Members…'), findsOneWidget);
    expect(find.text('Only its owner can change this space.'), findsOneWidget);
    expect(find.text('Rename…'), findsNothing);
    expect(find.text('Delete space…'), findsNothing);
  });

  testWidgets('an archived space’s owner can only delete it', (tester) async {
    final backend = FakeBackend(paired: true)
      ..spaceList.add(
        const SpaceInfo(
          slug: 'team',
          name: 'Team',
          role: 'owner',
          agents: 'read_write',
          archived: true,
          members: 1,
          repos: [],
        ),
      );
    await pumpShell(tester, backend: backend);
    await _spaceMenu(tester);
    expect(find.text('Delete space…'), findsOneWidget);
    expect(find.text('Rename…'), findsNothing);
    expect(find.text('Transfer ownership…'), findsNothing);
  });

  testWidgets('Rename… renames the space, redrawing only its heading', (tester) async {
    final backend = await pumpShell(tester, backend: _withTeam());
    await _spaceMenu(tester);
    await tester.tap(find.text('Rename…'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Links to it keep working.'), findsOneWidget);
    await tester.enterText(find.byType(TextField).last, 'Crew');
    final counts = BuildCounts()..start();
    await tester.tap(find.text('Rename'));
    await tester.pumpAndSettle();
    expect(backend.spaceEdits.single, ('rename', 'team', 'Crew'));
    expect(find.text('Renamed Team to Crew.'), findsOneWidget);
    expect(counts.of(Sidebar), 0);
  });

  testWidgets('choosing what agents may do sets it and checks it', (tester) async {
    final backend = await pumpShell(tester, backend: _withTeam());
    await _spaceMenu(tester);
    await tester.tap(find.text('Agents: read only'));
    await tester.pumpAndSettle();
    expect(backend.spaceEdits.single, ('agents', 'team', 'read_only'));
    expect(find.text('Agents can now only read Team.'), findsOneWidget);

    await _spaceMenu(tester);
    final row = find.ancestor(
      of: find.text('Agents: read only'),
      matching: find.byWidgetPredicate(
        (widget) => widget is Semantics && widget.properties.checked == true,
      ),
    );
    expect(row, findsWidgets);
  });

  testWidgets('Transfer ownership… hands it to a full member', (tester) async {
    final backend = await pumpShell(tester, backend: _withTeam());
    await _spaceMenu(tester);
    await tester.tap(find.text('Transfer ownership…'));
    await tester.pumpAndSettle();
    expect(find.text('Ada'), findsNothing);
    await tester.tap(find.text('Grace'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Transfer'));
    await tester.pumpAndSettle();
    expect(backend.spaceEdits.single, ('transfer', 'team', 'grace'));
    expect(find.text('Grace now owns Team. You’re an editor.'), findsOneWidget);
  });

  testWidgets('Transfer ownership… lists the members again on Try again', (tester) async {
    final backend = await pumpShell(tester, backend: _withTeam());
    backend.memberFailures.add(
      const BridgeError(code: 'SERVER_OFFLINE', message: 'The server can’t be reached.'),
    );
    await _spaceMenu(tester);
    await tester.tap(find.text('Transfer ownership…'));
    await tester.pumpAndSettle();
    expect(find.text('Couldn’t read its members. The server can’t be reached.'), findsOneWidget);
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(find.text('Grace'), findsOneWidget);
  });

  testWidgets('Delete space… needs its name typed, then deletes it', (tester) async {
    final backend = await pumpShell(tester, backend: _withTeam());
    await _spaceMenu(tester);
    await tester.tap(find.text('Delete space…'));
    await tester.pumpAndSettle();
    expect(find.textContaining('It goes for all 2 members, you included'), findsOneWidget);
    await tester.enterText(find.byType(TextField).last, 'Team');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete space'));
    await tester.pumpAndSettle();
    expect(backend.spaceEdits.single, ('delete', 'team', ''));
    expect(backend.spaceList, isEmpty);
    expect(find.text('Deleted Team.'), findsOneWidget);
  });

  testWidgets('a change the server refuses says why', (tester) async {
    final backend = await pumpShell(tester, backend: _withTeam());
    backend.spaceEditFailures.add(
      const BridgeError(code: 'FORBIDDEN', message: 'Only the owner can do that.'),
    );
    await _spaceMenu(tester);
    await tester.tap(find.text('Agents: none'));
    await tester.pumpAndSettle();
    expect(
      find.text('Couldn’t change agent access for Team. Only the owner can do that.'),
      findsOne,
    );
  });

  testWidgets('Recent changes lists who changed what, and a row unfolds its diff', (tester) async {
    await pumpShell(tester, backend: _withTeam());
    await _spaceMenu(tester);
    await tester.tap(find.text('Recent changes'));
    await tester.pumpAndSettle();

    expect(find.text('Changes in Team'), findsWidgets);
    expect(find.text('Plans'), findsOneWidget);
    expect(find.textContaining('Grace’s agent'), findsOneWidget);

    await tester.tap(find.text('Plans'));
    await tester.pumpAndSettle();
    expect(
      find.byWidgetPredicate((w) => w is Text && w.semanticsLabel == 'Removed: Ship the calendar'),
      findsOneWidget,
    );
    expect(
      find.byWidgetPredicate(
        (w) => w is Text && w.semanticsLabel == 'Added: Ship the calendar and the share dialog',
      ),
      findsOneWidget,
    );
    expect(find.text('Open page'), findsOneWidget);
  });

  testWidgets('a short page still offers older changes', (tester) async {
    final backend = _withTeam()
      ..changes['team'] = [
        for (final at in [1, 2, 3])
          SpaceChange(
            commit: 'c$at',
            at: 1765180800 - at * 60,
            path: 'space:team:Plans $at.md',
            user: 'grace',
            name: 'Grace',
            actor: 'user',
          ),
      ];
    await pumpShell(tester, backend: backend);
    await _spaceMenu(tester);
    await tester.tap(find.text('Recent changes'));
    await tester.pumpAndSettle();
    expect(find.text('Show older changes'), findsOneWidget);

    final older = Completer<void>();
    backend.olderChangesGate = older;
    await tester.tap(find.text('Show older changes'));
    await tester.pump();
    expect(find.bySemanticsLabel('Reading older changes'), findsOneWidget);
    expect(find.text('Show older changes'), findsNothing);

    older.complete();
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('Reading older changes'), findsNothing);
    expect(find.text('Show older changes'), findsNothing);
    expect(find.textContaining('Plans 3'), findsOneWidget);
  });

  testWidgets('a diff shows it is loading, and a failed one offers Try again', (tester) async {
    final backend = await pumpShell(tester, backend: _withTeam());
    await _spaceMenu(tester);
    await tester.tap(find.text('Recent changes'));
    await tester.pumpAndSettle();

    final gate = Completer<void>();
    backend
      ..changeDiffGate = gate
      ..changeDiffFailures.add(
        const BridgeError(code: 'SERVER_OFFLINE', message: 'The server can’t be reached.'),
      );
    await tester.tap(find.text('Plans'));
    await tester.pump();
    expect(find.bySemanticsLabel('Loading change'), findsOneWidget);

    gate.complete();
    await tester.pumpAndSettle();
    expect(find.text('Couldn’t read the change. The server can’t be reached.'), findsOneWidget);

    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Couldn’t read the change'), findsNothing);
    expect(find.text('Open page'), findsOneWidget);
  });
}
