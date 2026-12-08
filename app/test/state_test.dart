import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/tree.dart';
import 'package:cortexmd/src/state/palette_state.dart';
import 'package:cortexmd/src/state/sidebar_state.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';

List<String> titles(List<VisibleRow> rows) => [for (final shown in rows) shown.row.title];

void main() {
  final tree = SideTree(side: SideKind.local, rows: localRows);

  group('sidebar rows', () {
    test('folded pages hide their sub-pages', () {
      expect(titles(unfoldedRows(tree, {})), ['Projects', 'Journal', 'Reading list']);
      expect(titles(unfoldedRows(tree, {'Projects.md'})), [
        'Projects',
        'Native app',
        'Editor spike',
        'Journal',
        'Reading list',
      ]);
    });

    test('a search lists matching pages flat, with their parent', () {
      final found = matchingRows(tree, 'SPIKE');
      expect(titles(found), ['Editor spike']);
      expect(found.single.parentTitle, 'Projects');
      expect(found.single.depth, 0);
    });

    test('unfolding changes only its own side', () {
      final state = SidebarState()
        ..showTrees([
          SideTree(side: SideKind.server, rows: [row('server:Notes.md', 'Notes')]),
          tree,
        ]);
      var serverChanges = 0;
      state.rowsOf(SideKind.server).addListener(() => serverChanges++);

      state.toggle('Projects.md');

      expect(state.sides.value, [SideKind.server, SideKind.local]);
      expect(titles(state.rowsOf(SideKind.local).value), contains('Native app'));
      expect(serverChanges, 0);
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
        ..openView(const BinTarget());
      expect(tabs.tabs.value, hasLength(3));
      expect(tabs.current.value, isA<BinTarget>());
    });

    test('stepping goes round from the ends', () {
      final tabs = TabsState()..open(const SettingsTarget());
      tabs.step(1);
      expect(tabs.current.value, isA<NewTabTarget>());
      tabs.step(-1);
      expect(tabs.current.value, isA<SettingsTarget>());
    });
  });

  group('palette', () {
    test('an older search answering late does not replace a newer one', () async {
      final palette = PaletteState(FakeBackend());
      final older = palette.search('journal');
      final newer = palette.search('reading');
      await Future.wait([older, newer]);
      expect(palette.results.value.query, 'reading');
      expect(palette.chosen?.title, 'Reading list');
    });

    test('the selection goes round, and an empty query clears the results', () async {
      final palette = PaletteState(FakeBackend());
      await palette.search('e');
      palette.move(-1);
      expect(palette.chosen?.title, 'Reading list');
      await palette.search('  ');
      expect(palette.results.value.hits, isEmpty);
      expect(palette.chosen, isNull);
    });

    test('a failed search says why', () async {
      final palette = PaletteState(_FailingBackend());
      await palette.search('x');
      expect(palette.results.value.failure, 'The index is busy.');
    });
  });
}

class _FailingBackend extends FakeBackend {
  @override
  Future<List<SearchHit>> search(String query) async =>
      throw const BridgeError(code: 'INTERNAL', message: 'The index is busy.');
}
