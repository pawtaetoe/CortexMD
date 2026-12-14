// Someone is editing a space page (docs/06 §8, Presence): who, in words; a dot after the
// page's title in the tree and the words in its header, from the first look and as events
// come; this device saying which space page it edits while focus is in it; and an event
// rebuilding only the dot of its page.
import 'dart:convert';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/state/presence_state.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/presence_marks.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _bea = PageEditor(user: 'bea', name: 'Bea');
const _cai = PageEditor(user: 'cai', name: 'Cai');

FakeBackend _withSpace({String role = 'editor'}) => FakeBackend(paired: true)
  ..spaceList.add(
    SpaceInfo(
      slug: 'team',
      name: 'Team',
      role: role,
      agents: 'read_write',
      archived: false,
      members: 3,
      repos: const [],
    ),
  )
  ..pages['space:team'] = {'space:team:Plans.md': 'Plans', 'space:team:Notes.md': 'Notes'}
  ..presence['team'] = [
    const PageEditing(path: 'space:team:Plans.md', editors: [_bea]),
  ];

String _payload(String path, List<PageEditor> editors) => jsonEncode({
  'slug': 'team',
  'path': path,
  'users': [
    for (final editor in editors) {'user': editor.user, 'name': editor.name},
  ],
});

Future<void> _hear(
  WidgetTester tester,
  FakeBackend backend,
  String path,
  List<PageEditor> editors,
) async {
  backend.eventSink.add(AppEvent(name: 'presence', payload: _payload(path, editors)));
  await tester.pumpAndSettle();
}

Finder _row(String title) => find.descendant(of: find.byType(RowBody), matching: find.text(title));

Finder _dotOf(String title) => find.descendant(
  of: find.ancestor(of: _row(title), matching: find.byType(RowBody)),
  matching: find.byType(EditorsDot),
);

Future<void> _open(WidgetTester tester, String title) async {
  await tester.tap(_row(title));
  await tester.pumpAndSettle();
}

// Focus into the open page's title.
Future<void> _focusPage(WidgetTester tester, String title) async {
  await tester.tap(
    find.descendant(
      of: find.byType(NoteView),
      matching: find.byWidgetPredicate(
        (widget) => widget is EditableText && widget.controller.text == title,
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  test('who is editing, in words', () {
    const dee = PageEditor(user: 'dee', name: 'Dee');
    const eve = PageEditor(user: 'eve', name: 'Eve');
    expect(editingWords([_bea]), 'Bea is editing');
    expect(editingWords([_bea, _cai]), 'Bea and Cai are editing');
    expect(editingWords([_bea, _cai, dee]), 'Bea, Cai and Dee are editing');
    expect(editingWords([_bea, _cai, dee, eve]), 'Bea, Cai and 2 others are editing');
  });

  group('the state', () {
    test('asks each space once, keeps events, and keeps other pages’ lists as they were', () {
      final asked = <String>[];
      final said = <String?>[];
      final state = PresenceState((slug) {
        asked.add(slug);
        return [
          const PageEditing(path: 'space:team:Plans.md', editors: [_bea]),
        ];
      }, said.add);
      final team = SpaceInfo(
        slug: 'team',
        name: 'Team',
        role: 'editor',
        agents: 'none',
        archived: false,
        members: 2,
        repos: const [],
      );
      state.spacesListed([team]);
      state.spacesListed([team]);
      expect(asked, ['team']);
      expect(state.editing.value, {
        'space:team:Plans.md': [_bea],
      });

      final plans = state.editing.value['space:team:Plans.md'];
      state.heard(_payload('space:team:Notes.md', [_cai]));
      expect(identical(state.editing.value['space:team:Plans.md'], plans), isTrue);
      expect(state.editing.value['space:team:Notes.md'], [_cai]);
      state.heard(_payload('space:team:Notes.md', []));
      expect(state.editing.value.containsKey('space:team:Notes.md'), isFalse);
      // Only spaces' pages.
      state.heard(_payload('shared:acme:acme.md', [_cai]));
      expect(state.editing.value.keys, ['space:team:Plans.md']);

      state.editingHere('space:team:Plans.md');
      state.editingHere('space:team:Plans.md');
      state.leftEditing('space:team:Notes.md');
      state.leftEditing('space:team:Plans.md');
      expect(said, ['space:team:Plans.md', null]);
    });
  });

  testWidgets('the tree shows a dot after the page others edit, its words read with the title', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final backend = _withSpace();
    await pumpShell(tester, backend: backend);
    expect(_dotOf('Plans'), findsOneWidget);
    expect(_dotOf('Notes'), findsNothing);
    expect(find.byTooltip('Bea is editing'), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp(r'Plans[\s\S]*Bea is editing')), findsOneWidget);

    await _hear(tester, backend, 'space:team:Notes.md', [_bea, _cai]);
    expect(_dotOf('Notes'), findsOneWidget);
    expect(find.byTooltip('Bea and Cai are editing'), findsOneWidget);
    await _hear(tester, backend, 'space:team:Plans.md', []);
    expect(_dotOf('Plans'), findsNothing);
    semantics.dispose();
  });

  testWidgets('the open page’s header says who else is editing it', (tester) async {
    final backend = _withSpace();
    await pumpShell(tester, backend: backend);
    await _open(tester, 'Plans');
    final note = find.descendant(
      of: find.byType(EditorsNote),
      matching: find.text('Bea is editing'),
    );
    expect(note, findsOneWidget);
    await _hear(tester, backend, 'space:team:Plans.md', []);
    expect(note, findsNothing);
  });

  group('on a phone', () {
    const phone = Size(390, 844);

    Finder barWords(String words) =>
        find.descendant(of: find.byType(EditorsNote), matching: find.text(words));

    // The bar's own title, not the page's editable one.
    Finder barTitle(String title) =>
        find.byWidgetPredicate((widget) => widget is Text && widget.data == title);

    testWidgets('a space page others edit says so under its title, and read out', (tester) async {
      final semantics = tester.ensureSemantics();
      final backend = _withSpace();
      await pumpShell(tester, backend: backend, size: phone);
      await _open(tester, 'Plans');
      expect(barWords('Bea is editing'), findsOneWidget);
      // Read out with the title, as the tree's row is.
      expect(tester.getSemantics(find.byType(EditorsNote)).label, 'Plans\nBea is editing');

      await _hear(tester, backend, 'space:team:Plans.md', [_bea, _cai]);
      expect(barWords('Bea and Cai are editing'), findsOneWidget);
      expect(barWords('Bea is editing'), findsNothing);
      expect(tester.takeException(), isNull);
      semantics.dispose();
    });

    testWidgets('with no one editing, the line says nothing and is not read out', (tester) async {
      final semantics = tester.ensureSemantics();
      final backend = _withSpace();
      await pumpShell(tester, backend: backend, size: phone);
      await _open(tester, 'Notes');
      expect(barWords('Bea is editing'), findsNothing);
      expect(find.bySemanticsLabel(RegExp('is editing|are editing')), findsNothing);
      semantics.dispose();
    });

    testWidgets('a page outside the spaces has no line', (tester) async {
      // No linked repositories, so Local's GitHub rows don't push Journal off the phone's list.
      await pumpShell(tester, backend: _withSpace()..github.repos = [], size: phone);
      await _open(tester, 'Journal');
      expect(find.byType(EditorsNote), findsNothing);
    });

    testWidgets('the title and the bar keep their place as editors come and go', (tester) async {
      final backend = _withSpace();
      await pumpShell(tester, backend: backend, size: phone);
      await _open(tester, 'Notes');
      final title = barTitle('Notes');
      final before = tester.getTopLeft(title);
      final barHeight = tester.getBottomLeft(find.byType(EditorsNote)).dy;

      await _hear(tester, backend, 'space:team:Notes.md', [_bea]);
      expect(barWords('Bea is editing'), findsOneWidget);
      expect(tester.getTopLeft(title), before);
      expect(tester.getBottomLeft(find.byType(EditorsNote)).dy, barHeight);

      await _hear(tester, backend, 'space:team:Notes.md', []);
      expect(tester.getTopLeft(title), before);
      expect(tester.getBottomLeft(find.byType(EditorsNote)).dy, barHeight);
    });

    testWidgets('three names and then others fit the line without overflow', (tester) async {
      final backend = _withSpace();
      await pumpShell(tester, backend: backend, size: const Size(360, 800));
      await _open(tester, 'Notes');
      const dee = PageEditor(user: 'dee', name: 'Dee');
      const eve = PageEditor(user: 'eve', name: 'Eve');
      await _hear(tester, backend, 'space:team:Notes.md', [_bea, _cai, dee, eve]);
      expect(barWords('Bea, Cai and 2 others are editing'), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  });

  testWidgets('focus in a space page says it is being edited, and leaving it stops', (
    tester,
  ) async {
    final backend = _withSpace();
    // Tall enough that Local's GitHub group leaves every page in the tree built.
    await pumpShell(tester, backend: backend, size: const Size(1440, 1200));
    await _open(tester, 'Plans');
    expect(backend.editingSaid, isEmpty);
    await _focusPage(tester, 'Plans');
    expect(backend.editingSaid, ['space:team:Plans.md']);
    // Another page takes over; a local one says nothing of its own.
    await _open(tester, 'Notes');
    await _focusPage(tester, 'Notes');
    expect(backend.editingSaid, ['space:team:Plans.md', null, 'space:team:Notes.md']);
    await _open(tester, 'Journal');
    await _focusPage(tester, 'Journal');
    expect(backend.editingSaid.last, isNull);
    expect(backend.editingSaid.where((path) => path == 'Journal.md'), isEmpty);
  });

  testWidgets('a page the user can only read says nothing', (tester) async {
    final backend = _withSpace(role: 'viewer');
    await pumpShell(tester, backend: backend);
    await _open(tester, 'Plans');
    await _focusPage(tester, 'Plans');
    expect(backend.editingSaid, isEmpty);
  });

  testWidgets('render scope: an event rebuilds only its page’s dot', (tester) async {
    final backend = _withSpace();
    await pumpShell(tester, backend: backend);
    await _open(tester, 'Plans');
    final counts = BuildCounts()..start();
    await _hear(tester, backend, 'space:team:Notes.md', [_cai]);
    expect(counts.of(EditorsDot), 1);
    expect(counts.of(EditorsNote), 0);
    expect(counts.of(RowBody), 0);
    expect(counts.of(TreeRowTile), 0);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(NoteView), 0);
    expect(counts.of(MainArea), 0);
  });
}
