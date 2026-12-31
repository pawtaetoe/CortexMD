// Long names and large text: no layout errors in the views that hold them, names given the
// room there is, and a cut one shown whole under the pointer.
import 'dart:async';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/ui/folder/folder_board.dart';
import 'package:cortexmd/src/ui/folder/folder_gallery.dart';
import 'package:cortexmd/src/ui/folder/folder_table.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/choice_strip.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/layout.dart';
import 'package:cortexmd/src/ui/page/property_fields.dart' show StatusChip, TagsField;
import 'package:cortexmd/src/ui/phone/bottom_nav.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/editor_harness.dart';
import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/shown_text.dart';
import 'support/sweep.dart';
import 'support/tiptap.dart';

const _long = 'Quarterly planning, infrastructure migration checklist and rollback notes';
const _longPath = 'Projects/Quarterly planning.md';
const _tags = ['infrastructure-migration-checklist', 'needs-review-by-the-whole-team'];
const _space = SpaceInfo(
  slug: 'platform',
  name: 'Platform engineering',
  role: 'owner',
  agents: 'read_write',
  archived: false,
  members: 1,
  repos: [],
);
const _widths = <double>[320, 390, 640, 834, 1280];
const _wide = Size(1440, 900);

FakeBackend _backend() => FakeBackend(paired: true)
  ..pages['local']![_longPath] = _long
  ..properties[_longPath] = {'tags': _tags, 'status': 'active'}
  ..spaceList.add(_space)
  ..changes['platform'] = [
    const SpaceChange(
      commit: 'c1',
      at: 1765180800,
      path: 'space:platform:Restoring the database after a failed migration.md',
      user: 'grace',
      name: 'Grace',
      actor: 'agent',
    ),
  ]
  ..binned['local'] = [
    const BinEntry(
      id: 1,
      path: 'Restoring the database.md',
      title: 'Restoring the database',
      subPages: 2,
      binnedAt: 1765180800,
    ),
  ];

Future<void> _pump(WidgetTester tester, FutureOr<void> Function() open, {Size size = _wide}) async {
  await pumpShell(tester, backend: _backend(), size: size);
  await open();
  await tester.pumpAndSettle();
}

void _page(WidgetTester tester, String path, String title) =>
    unawaited(shellWorkspace(tester).openPage(path, title));

Future<void> _folder(WidgetTester tester, PageMode mode, {Size size = _wide}) => _pump(tester, () {
  shellWorkspace(tester).views.set('Projects.md', mode);
  _page(tester, 'Projects.md', 'Projects');
}, size: size);

void _atScale(WidgetTester tester, double scale) {
  tester.platformDispatcher.textScaleFactorTestValue = scale;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
}

Future<void> _compare(WidgetTester tester) async {
  const copy = 'Journal.conflict-1.md';
  final backend = _backend()
    ..pages['local']![copy] = 'Journal (conflict copy)'
    ..conflicts[copy] = 'Journal.md';
  await pumpShell(tester, backend: backend, size: _wide);
  _page(tester, copy, 'Journal (conflict copy)');
  await tester.pumpAndSettle();
  await tester.tap(find.text('Compare'));
  await tester.pumpAndSettle();
}

void main() {
  setUpAll(loadAppFonts);

  final views = <String, Future<void> Function(WidgetTester tester)>{
    'the Bin': (tester) => _pump(tester, () => shellWorkspace(tester).openBin()),
    'Compare versions': _compare,
    'a space’s changes': (tester) =>
        _pump(tester, () => shellWorkspace(tester).openChanges(_space)),
    'a page with long tags': (tester) => _pump(tester, () => _page(tester, _longPath, _long)),
    'a folder’s table': (tester) => _folder(tester, PageMode.table),
    'a folder’s board': (tester) => _folder(tester, PageMode.kanban),
  };
  for (final MapEntry(key: name, value: open) in views.entries) {
    testWidgets('$name fits every window at every text size', (tester) async {
      await sweep(
        tester,
        open: () => open(tester),
        widths: _widths,
        leastDesktop: 640,
        check: (_) async {},
      );
    });
  }

  Finder cell(String name) =>
      find.descendant(of: find.byType(FolderTable), matching: find.text(name));

  testDesktop('the table’s names take the width left over', (tester) async {
    await _folder(tester, PageMode.table, size: const Size(1920, 1080));
    final name = cell(_long);
    expect(tester.getSize(name).width, greaterThan(260));
    expect(paragraphOf(tester, name).didExceedMaxLines, isFalse);
    // Its heading's column is as wide, so the others still line up.
    final status = tester.getTopLeft(cell('Status')).dx;
    final chip = find.descendant(of: find.byType(FolderTable), matching: find.byType(StatusChip));
    expect(tester.getTopLeft(chip.first).dx, closeTo(status, Space.md));

    // Narrow, it keeps its least width and the table scrolls sideways.
    tester.view.physicalSize = const Size(700, 700);
    await tester.pumpAndSettle();
    expect(
      tester.getTopLeft(cell('Status')).dx - tester.getTopLeft(cell('Name')).dx,
      greaterThanOrEqualTo(260),
    );
  });

  testDesktop('a board card shows its whole name', (tester) async {
    await _folder(tester, PageMode.kanban);
    final name = find.descendant(of: find.byType(FolderBoard), matching: find.text(_long));
    expect(paragraphOf(tester, name).didExceedMaxLines, isFalse);
    final more = find.descendant(
      of: find.ancestor(of: name, matching: find.byType(Row)).first,
      matching: find.byIcon(AppIcons.more),
    );
    expect(tester.getRect(more).overlaps(tester.getRect(name)), isFalse);
  });

  group('hovering a name', () {
    Future<void> hover(WidgetTester tester, Finder name) async {
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      addTearDown(mouse.removePointer);
      await mouse.moveTo(tester.getCenter(name));
      await tester.pump();
      await tester.pumpAndSettle(const Duration(seconds: 1));
    }

    final places = <String, (PageMode, Type)>{
      'the table': (PageMode.table, FolderTable),
      'the gallery': (PageMode.gallery, FolderGallery),
      'a tab': (PageMode.document, TabFace),
      'the tree': (PageMode.document, RowBody),
    };
    for (final MapEntry(key: place, value: (mode, view)) in places.entries) {
      testDesktop('shows a cut one whole in $place', (tester) async {
        await _folder(tester, mode, size: const Size(1100, 800));
        if (mode == PageMode.document) {
          _page(tester, _longPath, _long);
          shellWorkspace(tester).sidebar.revealPage(_longPath);
          await tester.pumpAndSettle();
        }
        final name = find.descendant(of: find.byType(view), matching: find.text(_long));
        expect(paragraphOf(tester, name.first).didExceedMaxLines, isTrue);
        final shown = find.text(_long).evaluate().length;

        await hover(tester, name.first);
        expect(find.text(_long), findsNWidgets(shown + 1));
      });
    }

    testDesktop('shows nothing more of one that is whole', (tester) async {
      await _folder(tester, PageMode.table);
      final shown = find.text('Native app').evaluate().length;
      await hover(tester, cell('Native app'));
      expect(find.text('Native app'), findsNWidgets(shown));
    });
  });

  testWidgets('Add tag takes a finger’s target', (tester) async {
    await _pump(tester, () => _page(tester, _longPath, _long), size: const Size(390, 844));
    final field = find.descendant(of: find.byType(TagsField), matching: find.byType(TextField));
    expect(tester.getSize(field).height, greaterThanOrEqualTo(minHit(tester.element(field))));
  });

  for (final width in const [320.0, 390.0]) {
    testWidgets('the phone’s bar names its places whole at 2x, ${width.toInt()} wide', (
      tester,
    ) async {
      _atScale(tester, 2);
      await _pump(tester, () {}, size: Size(width, 700));
      final names = find.byType(NavItem);
      final sizes = {
        for (var at = 0; at < names.evaluate().length; at++)
          () {
            final name = find.descendant(of: names.at(at), matching: find.byType(Text));
            expect(paragraphOf(tester, name).didExceedMaxLines, isFalse);
            return tester.widget<Text>(name).style!.fontSize;
          }(),
      };
      expect(sizes, hasLength(1));
    });
  }

  testDesktop('the page menu gives its strips the text size asked for', (tester) async {
    _atScale(tester, 2);
    await _pump(tester, () => _page(tester, 'Journal.md', 'Journal'));
    await tester.tap(find.bySemanticsLabel('Page menu'));
    await tester.pumpAndSettle();
    final strip = find.byWidgetPredicate((widget) => widget is ChoiceStrip);
    expect(strip, findsWidgets);
    for (var at = 0; at < strip.evaluate().length; at++) {
      // As drawn, against as laid out.
      expect(tester.getRect(strip.at(at)).width, closeTo(tester.getSize(strip.at(at)).width, 1));
    }
  });

  testDesktop('the block menu names Move up at 2x', (tester) async {
    _atScale(tester, 2);
    final (editor, _) = await openPage(tester, doc([p('One.'), p('Two.'), p('Three.')]));
    await caret(tester, editor, 1, 0);
    await press(tester, LogicalKeyboardKey.slash, control: true);
    await tester.pumpAndSettle();
    final name = paragraphOf(tester, find.text('Move up'));
    expect(shownLetters(name), 'Move up'.length);
  });

  testWidgets('an open pull request’s name shows whole on a phone at 2x', (tester) async {
    _atScale(tester, 2);
    await _pump(
      tester,
      () => shellWorkspace(tester).openPull('local', 'octo/notes#21'),
      size: const Size(390, 844),
    );
    final names = find.text('Week view keeps all-day events');
    expect(names, findsWidgets);
    expect(paragraphOf(tester, names.last).didExceedMaxLines, isFalse);
  });
}
