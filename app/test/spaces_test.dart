// Spaces: New space, Make into a space… with its progress, the space menu's Members and
// Move back to personal, and a space's Recent changes with a diff unfolded.
import 'dart:async';
import 'dart:convert';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/sharing.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/kit/hands.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/spaces/changes_view.dart';
import 'package:cortexmd/src/ui/spaces/space_dialogs.dart';
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart';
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

const _offline = BridgeError(code: 'SERVER_OFFLINE', message: 'The server can’t be reached.');

// Holds back or refuses adding members, and keeps whom each add named and their role.
class _SlowMembers extends FakeBackend {
  _SlowMembers() : super(paired: true);

  final added = <(String? user, String? email, String role)>[];
  // Awaited by the matching call while set.
  Completer<void>? suggesting;
  Completer<void>? adding;
  var refuses = false;

  @override
  Future<List<PickPerson>> peopleToPick() async {
    await suggesting?.future;
    return super.peopleToPick();
  }

  @override
  Future<AddedMember> addSpaceMember(
    String slug, {
    String? user,
    String? email,
    String? name,
    required String role,
  }) async {
    added.add((user, email, role));
    await adding?.future;
    if (refuses) throw _offline;
    return super.addSpaceMember(slug, user: user, email: email, name: name, role: role);
  }
}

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
    expect(find.bySemanticsLabel('Role: Can edit'), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp(r'’s role: Can edit$')), findsOneWidget);
    semantics.dispose();
    await tester.tap(find.text('Can edit').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Can view'));
    await tester.pumpAndSettle();
    expect(backend.members['team']![1].role, 'viewer');

    await tester.enterText(find.byType(TextField).last, 'new@example.org');
    await tester.pump();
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
    await tester.pump();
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

  group('who is added to a space:', () {
    const otherAlan = PickPerson(
      name: 'Alan Turing',
      email: 'alan@other.example.org',
      user: 'alan-2',
      peer: false,
    );

    Future<_SlowMembers> open(
      WidgetTester tester, {
      List<PickPerson> also = const [],
      void Function(_SlowMembers backend)? setup,
    }) async {
      final backend = _SlowMembers()
        ..spaceList.add(_team)
        ..pickable.addAll(also);
      setup?.call(backend);
      await pumpShell(tester, backend: backend);
      await _spaceMenu(tester);
      await tester.tap(find.text('Members…'));
      await tester.pumpAndSettle();
      return backend;
    }

    final field = find.byType(TextField).last;
    String shown(WidgetTester tester) => tester.widget<TextField>(field).controller!.text;

    // Not `pumpAndSettle`: Add spins while one is out.
    Future<void> beat(WidgetTester tester) async {
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
    }

    Future<void> type(WidgetTester tester, String text) async {
      await tester.enterText(field, text);
      await beat(tester);
    }

    Future<void> enter(WidgetTester tester) async {
      await tester.showKeyboard(field);
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await beat(tester);
    }

    testWidgets('a name two people have adds neither, and shows both with their address', (
      tester,
    ) async {
      final backend = await open(tester, also: [otherAlan]);
      await type(tester, 'Alan Turing');

      await enter(tester);
      await tester.tap(find.text('Add'));
      await tester.pumpAndSettle();

      expect(backend.added, isEmpty);
      expect(find.text('alan@example.com'), findsOneWidget);
      expect(find.text('alan@other.example.org'), findsOneWidget);
      expect(find.text('Pick someone from the list, or type their email address.'), findsOneWidget);
    });

    testWidgets('of two people with one name, the one picked, named by address in the field', (
      tester,
    ) async {
      final backend = await open(tester, also: [otherAlan]);
      await type(tester, 'alan');
      await tester.tap(find.text('alan@other.example.org'));
      await tester.pumpAndSettle();

      expect(shown(tester), 'alan@other.example.org');
      await tester.tap(find.text('Add'));
      await tester.pumpAndSettle();
      expect(backend.added, [('alan-2', null, 'editor')]);
    });

    testWidgets('a name one person has adds them only once picked', (tester) async {
      final backend = await open(tester);
      await type(tester, 'Alan Turing');
      await enter(tester);
      expect(backend.added, isEmpty);

      // By keyboard alone, so the field has to keep the focus.
      Future<void> enterAgain() async {
        await tester.testTextInput.receiveAction(TextInputAction.done);
        await beat(tester);
      }

      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await enterAgain();
      expect(backend.added, isEmpty);
      expect(shown(tester), 'Alan Turing');
      await enterAgain();
      expect(backend.added, [('alan', null, 'editor')]);
    }, variant: TargetPlatformVariant.desktop());

    testWidgets('an address someone else has as their name goes to that address', (tester) async {
      final backend = await open(
        tester,
        setup: (backend) => backend.pickable.insert(
          0,
          const PickPerson(
            name: 'alan@example.com',
            email: 'mallory@example.org',
            user: 'mallory',
            peer: false,
          ),
        ),
      );
      await type(tester, 'alan@example.com');
      await tester.tap(find.text('Add'));
      await tester.pumpAndSettle();
      expect(backend.added, [(null, 'alan@example.com', 'editor')]);
    });

    testWidgets('an address typed over a pick', (tester) async {
      final backend = await open(tester);
      await type(tester, 'grace');
      await tester.tap(find.text('Grace Hopper'));
      await tester.pumpAndSettle();
      await type(tester, 'new@example.org');
      await enter(tester);
      expect(backend.added, [(null, 'new@example.org', 'editor')]);
    });

    testWidgets('someone without an account is added at the address shown', (tester) async {
      final backend = await open(
        tester,
        also: const [PickPerson(name: 'Mary Shaw', email: 'mary@example.org', peer: true)],
      );
      await type(tester, 'mary');
      await tester.tap(find.text('mary@example.org'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Add'));
      await tester.pumpAndSettle();
      expect(backend.added, [(null, 'mary@example.org', 'editor')]);
    });

    testWidgets('nobody while the people are still on their way, then they show', (tester) async {
      final people = Completer<void>();
      final backend = await open(
        tester,
        also: [otherAlan],
        setup: (backend) => backend.suggesting = people,
      );
      await type(tester, 'Alan Turing');
      await enter(tester);

      people.complete();
      await tester.pumpAndSettle();
      expect(backend.added, isEmpty);
      expect(find.text('alan@example.com'), findsOneWidget);
      expect(find.text('alan@other.example.org'), findsOneWidget);
    });

    testWidgets('one person for a double Enter and a press', (tester) async {
      final adding = Completer<void>();
      final backend = await open(tester, setup: (backend) => backend.adding = adding);
      await type(tester, 'new@example.org');
      await enter(tester);
      await enter(tester);
      await tester.tap(find.text('Add'));
      await tester.pump();

      adding.complete();
      await tester.pumpAndSettle();
      expect(backend.added, hasLength(1));
      expect(shown(tester), isEmpty);
    });

    testWidgets('not whoever is typed while that is out, who stays in the field', (tester) async {
      final adding = Completer<void>();
      final backend = await open(tester, setup: (backend) => backend.adding = adding);
      await type(tester, 'new@example.org');
      await enter(tester);
      await type(tester, 'next@example.org');

      adding.complete();
      await tester.pumpAndSettle();
      expect(backend.added, [(null, 'new@example.org', 'editor')]);
      expect(shown(tester), 'next@example.org');
    });

    testWidgets('refused, the pick stays for another try', (tester) async {
      final backend = await open(tester, setup: (backend) => backend.refuses = true);
      await type(tester, 'alan');
      await tester.tap(find.text('alan@example.com'));
      await tester.pumpAndSettle();
      await enter(tester);
      expect(find.text('Couldn’t add Alan Turing. The server can’t be reached.'), findsOneWidget);

      backend.refuses = false;
      await enter(tester);
      expect(backend.added, [('alan', null, 'editor'), ('alan', null, 'editor')]);
      expect(find.textContaining('Couldn’t add'), findsNothing);
    });

    testWidgets('a name typed after the people couldn’t be read offers them once they can', (
      tester,
    ) async {
      final backend = await open(tester, setup: (backend) => backend.pickFailures.add(_offline));
      await type(tester, 'Alan Turing');
      expect(find.text('alan@example.com'), findsNothing);
      await tester.tap(find.text('Add'));
      await tester.pumpAndSettle();

      expect(backend.added, isEmpty);
      expect(find.text('alan@example.com'), findsOneWidget);
      expect(find.textContaining('Couldn’t look up'), findsNothing);
    });

    testWidgets('closing the dialog while the people or an add are out is quiet', (tester) async {
      final people = Completer<void>();
      final adding = Completer<void>();
      await open(
        tester,
        setup: (backend) => backend
          ..suggesting = people
          ..adding = adding,
      );
      await type(tester, 'new@example.org');
      await enter(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await discardTyped(tester);
      await tester.pumpAndSettle();
      expect(find.text('Members of Team'), findsNothing);

      people.complete();
      adding.complete();
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    });

    // A computer's window goes no narrower than 640.
    testWidgets('the dialog fits every width at 100% to 200% text, each address whole', (
      tester,
    ) async {
      addTearDown(tester.view.reset);
      addTearDown(tester.platformDispatcher.clearAllTestValues);
      const address = 'alan.turing@computing-laboratory-manchester.example.org';
      final workspace = Workspace(
        _SlowMembers()
          ..pickable.add(
            const PickPerson(name: 'Alan Turing', email: address, user: 'alan-2', peer: false),
          ),
      );
      tester.view
        ..devicePixelRatio = 1
        ..physicalSize = const Size(640, 700);
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => TextButton(
              onPressed: () => showMembers(context, workspace, _team),
              child: const Text('Open'),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();

      final narrowest = defaultTargetPlatform == TargetPlatform.linux ? 640.0 : 320.0;
      for (final scale in [1.0, 1.5, 2.0]) {
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        for (var width = narrowest; width <= 2560; width += 40) {
          tester.view.physicalSize = Size(width, 700);
          await tester.pump();
          // A dialog starts again as the window turns from a phone's to a tablet's.
          await type(tester, 'alan');
          final reason = '$width wide at $scale';
          expect(tester.takeException(), isNull, reason: reason);
          final line = tester.renderObject<RenderParagraph>(find.text(address));
          expect(line.didExceedMaxLines, isFalse, reason: reason);
        }
      }
      await tester.pumpWidget(const SizedBox());
      workspace.dispose();
    }, variant: const TargetPlatformVariant({TargetPlatform.android, TargetPlatform.linux}));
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
    expect(find.text('To leave it, ask its owner to remove you.'), findsOneWidget);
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
    expect(find.text('Grace now owns Team. You can still edit its pages.'), findsOneWidget);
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

  testDesktop('Delete space… needs its name typed, then deletes it', (tester) async {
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

  // Sync and outside writes are nobody's hand, so they get no mark.
  for (final (actor, who, mark) in [
    ('human', 'Grace', PersonMark),
    ('agent', 'Grace’s agent', AgentMark),
    ('sync', 'A synced device', null),
    ('outside', 'Another app', null),
  ]) {
    testWidgets('a change by “$actor” reads “$who”', (tester) async {
      final backend = _withTeam()
        ..changes['team'] = [
          SpaceChange(
            commit: 'c1',
            at: 1765180800,
            path: 'space:team:Plans.md',
            user: 'grace',
            name: 'Grace',
            actor: actor,
          ),
        ];
      await pumpShell(tester, backend: backend);
      await _spaceMenu(tester);
      await tester.tap(find.text('Recent changes'));
      await tester.pumpAndSettle();

      final row = find.byType(ChangeRow);
      expect(
        find.descendant(of: row, matching: find.textContaining(RegExp('^$who, '))),
        findsOneWidget,
      );
      for (final type in [PersonMark, AgentMark]) {
        expect(
          find.descendant(of: row, matching: find.byType(type)),
          type == mark ? findsOneWidget : findsNothing,
        );
      }
    });
  }

  // A member gets a deleted page's diff as one with no text before it: made and deleted at once.
  for (final (made, deleted, says, not) in [
    (true, true, 'Deleted this page.', 'Made this page.'),
    (false, true, 'Deleted this page.', 'Made this page.'),
    (true, false, 'Made this page.', 'Deleted this page.'),
  ]) {
    testWidgets('a change with made $made and deleted $deleted says "$says"', (tester) async {
      final backend = _withTeam()
        ..changeDiff = ChangeDiff(made: made, deleted: deleted, hunks: const []);
      await pumpShell(tester, backend: backend);
      await _spaceMenu(tester);
      await tester.tap(find.text('Recent changes'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Plans'));
      await tester.pumpAndSettle();
      expect(find.text(says), findsOneWidget);
      expect(find.text(not), findsNothing);
    });
  }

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
