// Spaces: New space, Make into a space… with its progress, the space menu's Members and
// Move back to personal, and a space's Recent changes with a diff unfolded.
import 'dart:async';
import 'dart:convert';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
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
    await tester.tap(find.text('Editor ▾').last);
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
    expect(find.text('- Ship the calendar'), findsOneWidget);
    expect(find.text('+ Ship the calendar and the share dialog'), findsOneWidget);
    expect(find.text('Open page'), findsOneWidget);
  });
}
