import 'package:cortexmd/src/core/device_store.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/tree.dart';
import 'package:cortexmd/src/state/agent_review.dart';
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
  final local = tree('local', SideKind.local, 'This device', rows);
  final server = tree('server', SideKind.server, 'Synced', rowsOf(serverPages, 'server:'));

  group('agentPath', () {
    test('a Server page is named as it is', () {
      expect(agentPath('server:Team notes.md', serverShown: true), 'Team notes.md');
    });

    test('a Local page is named as it is while only Local shows', () {
      expect(agentPath('Journal.md', serverShown: false), 'Journal.md');
      expect(agentPath('Projects/Native app.md', serverShown: false), 'Projects/Native app.md');
    });

    test('a Local page is named under @local/ while the Server side shows', () {
      expect(agentPath('Journal.md', serverShown: true), '@local/Journal.md');
      expect(
        agentPath('Projects/Native app.md', serverShown: true),
        '@local/Projects/Native app.md',
      );
    });

    test('a space page is named under its slug, whatever shows', () {
      expect(agentPath('space:team:Plans/Q1.md', serverShown: true), '@team/Plans/Q1.md');
      expect(agentPath('space:team:Plans/Q1.md', serverShown: false), '@team/Plans/Q1.md');
    });

    test('a page shared with the user is named under @shared/ and its root', () {
      expect(
        agentPath('shared:plan:Plan/Notes.md', serverShown: true),
        '@shared/plan/Plan/Notes.md',
      );
    });
  });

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

    test('unfolding changes only its own section', () {
      final state = SidebarState(MemoryDeviceStore())..showTrees([server, local]);
      var serverChanges = 0;
      state.rowsOf('server').addListener(() => serverChanges++);

      state.toggle('Projects');

      expect([for (final section in state.sections.value) section.id], ['server', 'local']);
      expect(titles(state.rowsOf('local').value), contains('Native app'));
      expect(serverChanges, 0);
    });

    test('unfolding a page fades its sub-pages in, and rows below slide down', () {
      final state = SidebarState(MemoryDeviceStore())..showTrees([local]);
      final before = state.generation;

      state.toggle('Projects');

      final shown = state.rowsOf('local').value;
      expect(
        [
          for (final row in shown)
            if (row.fresh) row.row.title,
        ],
        ['Editor spike', 'Native app'],
      );
      expect(shown.firstWhere((row) => row.row.title == 'Reading list').slide, -2);
      expect(shown.firstWhere((row) => row.row.title == 'Journal').slide, 0);
      expect(state.generation, before + 1);
    });

    test('folding a page slides the rows below it back up', () {
      final state = SidebarState(MemoryDeviceStore())..showTrees([local]);
      state.toggle('Projects');

      state.toggle('Projects');

      final shown = state.rowsOf('local').value;
      expect(shown.any((row) => row.fresh), isFalse);
      expect(shown.firstWhere((row) => row.row.title == 'Reading list').slide, 2);
    });

    test('unfolding a folded section fades all its rows in', () {
      final state = SidebarState(MemoryDeviceStore())..showTrees([local]);
      state.toggleSection('local');

      state.toggleSection('local');

      expect(state.rowsOf('local').value.every((row) => row.fresh), isTrue);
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

    test('revealing a page unfolds the pages holding it, instantly', () {
      final state = SidebarState(MemoryDeviceStore())..showTrees([local]);
      expect(titles(state.rowsOf('local').value), isNot(contains('Native app')));

      state.revealPage('Projects/Native app.md');

      final shown = state.rowsOf('local').value;
      expect(titles(shown), contains('Native app'));
      expect(shown.every((row) => row.slide == 0 && !row.fresh), isTrue);
      expect(state.isExpanded('Projects'), isTrue);
    });

    test('revealing a page nested deeper unfolds every parent, even a folder with no page', () {
      final deep = tree('local', SideKind.local, 'This device', [
        row('Garden', 'Garden', descendants: 2),
        row('Garden/Tomatoes.md', 'Tomatoes', depth: 1, descendants: 1),
        row('Garden/Tomatoes/Watering.md', 'Watering', depth: 2),
      ]);
      final state = SidebarState(MemoryDeviceStore())..showTrees([deep]);
      expect(titles(state.rowsOf('local').value), ['Garden']);

      state.revealPage('Garden/Tomatoes/Watering.md');

      expect(titles(state.rowsOf('local').value), ['Garden', 'Tomatoes', 'Watering']);
    });

    test('a page’s place names its holders by title, or by name where none is a page', () {
      final state = SidebarState(MemoryDeviceStore())..showTrees([local]);
      expect(state.placeOf('Projects/Native app.md'), 'Projects');
      expect(state.placeOf('Templates/Meeting notes.md'), 'Templates');
      expect(state.placeOf('Journal.md'), '');

      state.showTrees([server, local]);
      expect(state.placeOf('Templates/Meeting notes.md'), 'This device / Templates');
    });

    test('revealing a page of a folded section unfolds the section', () {
      final state = SidebarState(MemoryDeviceStore())..showTrees([server, local]);
      state.toggleSection('server');
      state.revealPage('server:Roadmap.md');
      expect(titles(state.rowsOf('server').value), contains('Roadmap'));
    });

    test('revealing a top-level page, or one already in sight, changes no rows', () {
      final state = SidebarState(MemoryDeviceStore())..showTrees([local]);
      var changes = 0;
      state.rowsOf('local').addListener(() => changes++);
      state.revealPage('Journal.md');
      state.toggle('Projects');
      changes = 0;
      state.revealPage('Projects/Native app.md');
      expect(changes, 0);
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
        [tree('local', SideKind.local, 'This device', moved)],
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

    test('a restored set whose active page is gone opens its neighbour', () {
      Map<String, Object?> kept(int active) => {
        'active': active,
        'tabs': [
          {'page': 'a.md', 'title': 'A'},
          {'page': 'b.md', 'title': 'B'},
          {'page': 'gone.md', 'title': 'Gone'},
          {'page': 'd.md', 'title': 'D'},
        ],
      };
      bool exists(String path) => path != 'gone.md';
      // The tab before it, as closing it would show, not the first tab.
      expect((TabsState()..restore(kept(2), exists)).current.value, const PageTarget('b.md', 'B'));
      // With none before it, the one after.
      final first = TabsState()
        ..restore({
          'active': 0,
          'tabs': [
            {'page': 'gone.md', 'title': 'Gone'},
            {'page': 'b.md', 'title': 'B'},
            {'page': 'c.md', 'title': 'C'},
          ],
        }, exists);
      expect(first.current.value, const PageTarget('b.md', 'B'));
      // A kept active tab stays active, past a gone one before it.
      expect((TabsState()..restore(kept(3), exists)).current.value, const PageTarget('d.md', 'D'));
    });

    test('a tab names a page as the page list does', () {
      final names = {'a.md': 'Heading One'};
      final tabs = TabsState()..listedTitle = (path) => names[path];
      tabs.show(const PageTarget('a.md', 'basics'));
      expect(tabs.current.value, const PageTarget('a.md', 'Heading One'));
      // A page the list doesn't have keeps the title it was opened with.
      tabs.open(const PageTarget('new.md', 'Fresh'));
      expect(tabs.current.value, const PageTarget('new.md', 'Fresh'));
      // Kept tabs come back under the listed name too.
      final again = TabsState()..listedTitle = (path) => names[path];
      again.restore({
        'active': 0,
        'tabs': [
          {'page': 'a.md', 'title': 'basics'},
        ],
      }, (_) => true);
      expect(again.current.value, const PageTarget('a.md', 'Heading One'));
    });
  });

  group('tab history', () {
    PageTarget page(String name) => PageTarget('$name.md', name);

    TabsState atC() => TabsState()
      ..show(page('a'))
      ..show(page('b'))
      ..show(page('c'));

    test('a new tab has nowhere to go', () {
      final tabs = TabsState();
      expect(tabs.canGoBack.value, isFalse);
      expect(tabs.canGoForward.value, isFalse);
      expect(tabs.back(), isFalse);
      expect(tabs.forward(), isFalse);
    });

    test('back and forward walk the pages shown, the New tab first', () {
      final tabs = atC();
      expect(tabs.canGoBack.value, isTrue);
      expect(tabs.canGoForward.value, isFalse);

      expect(tabs.back(), isTrue);
      expect(tabs.current.value, page('b'));
      expect(tabs.canGoForward.value, isTrue);
      expect(tabs.back(), isTrue);
      expect(tabs.back(), isTrue);
      expect(tabs.current.value, isA<NewTabTarget>());
      expect(tabs.canGoBack.value, isFalse);
      expect(tabs.back(), isFalse);

      expect(tabs.forward(), isTrue);
      expect(tabs.forward(), isTrue);
      expect(tabs.forward(), isTrue);
      expect(tabs.current.value, page('c'));
      expect(tabs.forward(), isFalse);
      expect(tabs.currentPath.value, 'c.md');
    });

    test('showing a page after going back drops what was ahead', () {
      final tabs = atC()..back();
      tabs.show(page('d'));
      expect(tabs.canGoForward.value, isFalse);
      tabs.back();
      expect(tabs.current.value, page('b'));
    });

    test('showing the page already shown, or it renamed, is not a step', () {
      final tabs = TabsState()..show(page('a'));
      tabs.show(page('a'));
      tabs.show(const PageTarget('a.md', 'Renamed'));
      expect(tabs.current.value, const PageTarget('a.md', 'Renamed'));
      tabs.back();
      expect(tabs.current.value, isA<NewTabTarget>());
    });

    test('each tab keeps its own history', () {
      final tabs = TabsState()
        ..show(page('a'))
        ..open(page('b'));
      expect(tabs.canGoBack.value, isFalse);
      tabs.select(tabs.tabs.value.first.id);
      expect(tabs.canGoBack.value, isTrue);
      tabs.back();
      expect(tabs.current.value, isA<NewTabTarget>());
    });

    test('it keeps the last 50 steps', () {
      final tabs = TabsState();
      for (var at = 0; at < 60; at++) {
        tabs.show(page('p$at'));
      }
      var steps = 0;
      while (tabs.back()) {
        steps++;
      }
      expect(steps, 50);
      expect(tabs.current.value, page('p9'));
    });

    test('pages that moved are followed, and pages binned are dropped', () {
      final tabs = atC();
      tabs.followMoves([const MovedPage(from: 'b.md', to: 'x/b.md')]);
      tabs.back();
      expect(tabs.current.value, const PageTarget('x/b.md', 'b'));
      tabs.forward();

      tabs.closeWithin('x/b.md');
      tabs.back();
      expect(tabs.current.value, page('a'));
      tabs.forward();
      expect(tabs.current.value, page('c'));
    });

    test('canGoBack tells only when it flips', () {
      final tabs = atC();
      var flips = 0;
      tabs.canGoBack.addListener(() => flips++);
      tabs.back();
      tabs.back();
      expect(flips, 0);
      tabs.back();
      expect(flips, 1);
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
