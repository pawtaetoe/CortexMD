import 'package:cortexmd/src/core/device_store.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/tree.dart';
import 'package:cortexmd/src/state/notices.dart';
import 'package:cortexmd/src/state/page_paths.dart';
import 'package:cortexmd/src/state/palette_state.dart';
import 'package:cortexmd/src/state/recents.dart';
import 'package:cortexmd/src/state/sidebar_state.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';

List<String> titles(List<VisibleRow> rows) => [for (final shown in rows) shown.row.title];

String? titleOf(PaletteItem? item) => switch (item) {
  PageItem(:final title) => title,
  CommandItem(:final command) => command.label,
  null => null,
};

PaletteState palette(FakeBackend backend, {List<RecentPage> recents = const []}) => PaletteState(
  backend,
  commands: () => [PaletteCommand('settings', 'Open Settings', () async {})],
  recents: () => recents,
  placeOf: (path) => path.contains('/') ? path.substring(0, path.lastIndexOf('/')) : '',
);

void main() {
  final rows = rowsOf(localPages, '');
  final local = tree('local', SideKind.local, 'Local', rows);
  final server = tree('server', SideKind.server, 'Server', rowsOf(serverPages, 'server:'));

  group('sidebar rows', () {
    test('folded pages hide their sub-pages', () {
      expect(titles(unfoldedRows(rows, {})), ['Journal', 'Projects', 'Reading list']);
      expect(titles(unfoldedRows(rows, {'Projects'})), [
        'Journal',
        'Projects',
        'Editor spike',
        'Native app',
        'Reading list',
      ]);
    });

    test('a search lists matching pages flat, with their parent', () {
      final found = matchingRows(rows, 'SPIKE');
      expect(titles(found), ['Editor spike']);
      expect(found.single.parentTitle, 'Projects');
      expect(found.single.depth, 0);
    });

    test('unfolding changes only its own section', () {
      final state = SidebarState(MemoryDeviceStore())..showTrees([server, local]);
      var serverChanges = 0;
      state.rowsOf('server').addListener(() => serverChanges++);

      state.toggle('Projects');

      expect([for (final section in state.sections.value) section.id], ['server', 'local']);
      expect(titles(state.rowsOf('local').value), contains('Native app'));
      expect(serverChanges, 0);
    });

    test('a folded section shows no rows, and stays folded on the device', () {
      final store = MemoryDeviceStore();
      final state = SidebarState(store)..showTrees([server, local]);
      state.toggleSection('server');
      expect(state.rowsOf('server').value, isEmpty);
      expect(state.foldedOf('server').value, isTrue);

      final again = SidebarState(store)..showTrees([server, local]);
      expect(again.rowsOf('server').value, isEmpty);
      again.reveal('server:Roadmap.md');
      expect(titles(again.rowsOf('server').value), contains('Roadmap'));
    });

    test('rows a move shifted slide from where they showed, and new ones fade in', () {
      final state = SidebarState(MemoryDeviceStore())..showTrees([local]);
      final moved = rowsOf(
        {...localPages}
          ..remove('Journal.md')
          ..['Projects/Journal.md'] = 'Journal',
        '',
      );
      state.toggle('Projects');
      state.showTrees(
        [tree('local', SideKind.local, 'Local', moved)],
        moves: [const MovedPage(from: 'Journal.md', to: 'Projects/Journal.md')],
      );

      final shown = state.rowsOf('local').value;
      final journal = shown.firstWhere((row) => row.row.title == 'Journal');
      final projects = shown.firstWhere((row) => row.row.title == 'Projects');
      expect(journal.fresh, isFalse);
      expect(journal.slide, lessThan(0));
      expect(projects.slide, 1);
    });
  });

  group('moves', () {
    test('a page may not move into itself, where it is, or out of a space', () {
      expect(canMoveTo('Journal.md', 'Projects.md'), isTrue);
      expect(canMoveTo('Projects.md', 'Projects/Native app.md'), isFalse);
      expect(canMoveTo('Projects/Native app.md', 'Projects.md'), isFalse);
      expect(canMoveTo('Projects/Native app.md', null), isTrue);
      expect(canMoveTo('Journal.md', null, 'server'), isTrue);
      expect(canMoveTo('space:team:Plan.md', null, 'local'), isFalse);
      expect(canMoveTo('Journal.md', 'shared:plan:Plan.md'), isFalse);
    });

    test('paths know their side and parent', () {
      expect(sideOf('server:a/b.md'), 'server');
      expect(sideOf('space:team:a.md'), 'space:team');
      expect(sideOf('a.md'), 'local');
      expect(parentOf('server:a/b.md'), 'server:a.md');
      expect(parentOf('a.md'), isNull);
    });
  });

  group('tabs', () {
    test('start with one New tab', () {
      final tabs = TabsState();
      expect(tabs.tabs.value, hasLength(1));
      expect(tabs.current.value, isA<NewTabTarget>());
    });

    test('showing a page sets the current path', () {
      final tabs = TabsState()..show(const PageTarget('a.md', 'A'));
      expect(tabs.currentPath.value, 'a.md');
      tabs.open(const SettingsTarget());
      expect(tabs.currentPath.value, isNull);
    });

    test('closing the active tab shows its right neighbour, else its left', () {
      final tabs = TabsState()
        ..show(const PageTarget('a.md', 'A'))
        ..open(const PageTarget('b.md', 'B'))
        ..open(const PageTarget('c.md', 'C'));
      tabs.select(tabs.tabs.value[1].id);
      tabs.close(tabs.activeId.value);
      expect(tabs.currentPath.value, 'c.md');
      tabs.close(tabs.activeId.value);
      expect(tabs.currentPath.value, 'a.md');
      tabs.close(tabs.activeId.value);
      expect(tabs.current.value, isA<NewTabTarget>());
      expect(tabs.tabs.value, hasLength(1));
    });

    test('a view already open is switched to, not opened again', () {
      final tabs = TabsState()
        ..openView(const BinTarget())
        ..open(const NewTabTarget())
        ..openView(const BinTarget('server'));
      expect(tabs.tabs.value, hasLength(3));
      expect(tabs.current.value, const BinTarget('server'));
    });

    test('stepping goes round from the ends', () {
      final tabs = TabsState()..open(const SettingsTarget());
      tabs.step(1);
      expect(tabs.current.value, isA<NewTabTarget>());
      tabs.step(-1);
      expect(tabs.current.value, isA<SettingsTarget>());
    });

    test('a moved tab keeps its entry and the active tab', () {
      final tabs = TabsState()
        ..show(const PageTarget('a.md', 'A'))
        ..open(const PageTarget('b.md', 'B'))
        ..open(const PageTarget('c.md', 'C'));
      final first = tabs.tabs.value.first;
      tabs.move(first.id, 2);
      expect(tabs.tabs.value.last, same(first));
      expect(tabs.currentPath.value, 'c.md');
    });

    test('a closed tab reopens where it was, New tabs aside', () {
      final tabs = TabsState()
        ..show(const PageTarget('a.md', 'A'))
        ..open(const PageTarget('b.md', 'B'))
        ..open(const NewTabTarget());
      tabs.close(tabs.tabs.value[1].id);
      tabs.close(tabs.activeId.value);
      expect(tabs.reopen(), isTrue);
      expect(tabs.tabs.value[1].target.value, const PageTarget('b.md', 'B'));
      expect(tabs.currentPath.value, 'b.md');
      expect(tabs.reopen(), isFalse);
    });

    test('tabs follow moved pages', () {
      final tabs = TabsState()..show(const PageTarget('a.md', 'A'));
      tabs.followMoves([const MovedPage(from: 'a.md', to: 'server:a.md')]);
      expect(tabs.currentPath.value, 'server:a.md');
    });

    test('kept tabs restore, leaving out pages gone', () {
      final tabs = TabsState()
        ..show(const PageTarget('a.md', 'A'))
        ..open(const PageTarget('gone.md', 'Gone'))
        ..open(const SettingsTarget());
      final kept = tabs.snapshot();

      final again = TabsState()..restore(kept, (path) => path != 'gone.md');
      expect(
        [for (final tab in again.tabs.value) tab.target.value],
        [const PageTarget('a.md', 'A'), isA<SettingsTarget>()],
      );
      expect(again.current.value, isA<SettingsTarget>());
    });
  });

  group('palette', () {
    test('an older search answering late does not replace a newer one', () async {
      final state = palette(FakeBackend());
      final older = state.search('journal');
      final newer = state.search('reading');
      await Future.wait([older, newer]);
      expect(state.results.value.query, 'reading');
      expect(titleOf(state.chosen), 'Reading list');
    });

    test('an empty query lists recent pages, then commands', () async {
      final state = palette(FakeBackend(), recents: const [RecentPage('Journal.md', 'Journal')]);
      state.show();
      expect(
        [for (final item in state.results.value.items) titleOf(item)],
        ['Journal', 'Open Settings'],
      );
      await state.search('e');
      state.move(-1);
      expect(titleOf(state.chosen), 'Open Settings');
      await state.search('  ');
      expect(titleOf(state.chosen), 'Journal');
    });

    test('a query lists matching commands after the pages', () async {
      final state = palette(FakeBackend());
      await state.search('settings');
      expect([for (final item in state.results.value.items) titleOf(item)], ['Open Settings']);
      expect(state.results.value.foundPages, isFalse);
    });

    test('a failed search says why', () async {
      final state = palette(_FailingBackend());
      await state.search('x');
      expect(state.results.value.failure, 'The index is busy.');
    });
  });

  group('recents', () {
    test('newest first, the open page left out, kept per vault', () {
      final store = MemoryDeviceStore();
      final recents = Recents(store)..load('/vault', (_) => true);
      recents
        ..opened('a.md', 'A')
        ..opened('b.md', 'B')
        ..opened('a.md', 'A');
      expect([for (final page in recents.latest('a.md')) page.path], ['b.md']);

      final again = Recents(store)..load('/vault', (path) => path != 'b.md');
      expect([for (final page in again.latest(null)) page.path], ['a.md']);
      expect((Recents(store)..load('/other', (_) => true)).latest(null), isEmpty);
    });
  });

  group('notices', () {
    // A widget test for its fake clock.
    testWidgets('at most three show, and each leaves on its own', (tester) async {
      final notices = Notices();
      for (final words in ['one', 'two', 'three', 'four']) {
        notices.say(words);
      }
      expect([for (final notice in notices.shown.value) notice.words], ['two', 'three', 'four']);
      await tester.pump(const Duration(seconds: 6));
      expect(notices.shown.value, isEmpty);
    });

    test('an action runs once and takes its notice away', () async {
      final notices = Notices();
      var undone = 0;
      notices.say('Moved.', actionLabel: 'Undo', action: () async => undone++);
      await notices.act(notices.shown.value.single);
      expect(undone, 1);
      expect(notices.shown.value, isEmpty);
      notices.dispose();
    });
  });
}

class _FailingBackend extends FakeBackend {
  @override
  Future<List<SearchHit>> search(String query) async =>
      throw const BridgeError(code: 'INTERNAL', message: 'The index is busy.');
}
