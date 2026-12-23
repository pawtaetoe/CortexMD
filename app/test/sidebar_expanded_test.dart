// The sidebar's unfolded pages (docs/03 §4): kept per vault on the device, so they stay
// unfolded after a restart, following moves and dropped when the page goes to the Bin.
import 'package:cortexmd/src/core/device_store.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/tree.dart';
import 'package:cortexmd/src/state/page_actions.dart';
import 'package:cortexmd/src/state/sidebar_state.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

// The fake backend's vault folder keys what is kept per vault.
const _key = 'expanded:/vault';

List<String> _titles(SidebarState state) => [
  for (final shown in state.rowsOf('local').value) shown.row.title,
];

Finder _inSidebar(String title) =>
    find.descendant(of: find.byType(Sidebar), matching: find.text(title));

void main() {
  final local = tree('local', SideKind.local, 'This device', rowsOf(localPages, ''));

  group('kept unfolded pages', () {
    test('expanded pages stay expanded after a restart', () {
      final store = MemoryDeviceStore();
      SidebarState(store)
        ..loadExpanded('/vault')
        ..showTrees([local])
        ..toggle('Projects');

      final again = SidebarState(store)
        ..loadExpanded('/vault')
        ..showTrees([local]);

      expect(_titles(again), ['Journal', 'Projects', 'Editor spike', 'Native app', 'Reading list']);
      expect(store.read(_key), ['Projects']);
    });

    test('each vault keeps its own, and folding drops a page from what is kept', () {
      final store = MemoryDeviceStore()..write('expanded:/other', ['Journal']);
      final state = SidebarState(store)
        ..loadExpanded('/vault')
        ..showTrees([local])
        ..toggle('Projects')
        ..toggle('Projects');

      expect(store.read(_key), isEmpty);
      expect(store.read('expanded:/other'), ['Journal']);
      expect(state.isExpanded('Journal'), isFalse);
    });

    test('reads only strings from what was kept', () {
      final store = MemoryDeviceStore()..write(_key, ['Projects', 3, null]);
      final state = SidebarState(store)..loadExpanded('/vault');
      expect(state.isExpanded('Projects'), isTrue);
      expect(
        (SidebarState(
          MemoryDeviceStore()..write(_key, 'Projects'),
        )..loadExpanded('/vault')).isExpanded('Projects'),
        isFalse,
      );
    });

    test('collapse all and revealing a page are kept too', () {
      final store = MemoryDeviceStore();
      final state = SidebarState(store)
        ..loadExpanded('/vault')
        ..showTrees([local])
        ..revealPage('Projects/Native app.md');
      expect(store.read(_key), ['Projects']);

      state.collapseAll('local');
      expect(store.read(_key), isEmpty);
    });

    test('an expanded folder stays expanded after a rename', () {
      final store = MemoryDeviceStore();
      final garden = tree('local', SideKind.local, 'This device', [
        row('Garden', 'Garden', descendants: 2),
        row('Garden/Tomatoes.md', 'Tomatoes', depth: 1, descendants: 1),
        row('Garden/Tomatoes/Watering.md', 'Watering', depth: 2),
      ]);
      final state = SidebarState(store)
        ..loadExpanded('/vault')
        ..showTrees([garden])
        ..revealPage('Garden/Tomatoes/Watering.md');

      state.followMoves([
        const MovedPage(from: 'Garden/Tomatoes.md', to: 'Garden/Peppers.md'),
        const MovedPage(from: 'Garden/Tomatoes/Watering.md', to: 'Garden/Peppers/Watering.md'),
      ]);

      expect(state.isExpanded('Garden'), isTrue);
      expect(state.isExpanded('Garden/Peppers'), isTrue);
      expect(state.isExpanded('Garden/Tomatoes'), isFalse);
      expect(store.read(_key), unorderedEquals(['Garden', 'Garden/Peppers']));
    });

    test('a page moved to the Bin, and its sub-pages, are no longer kept unfolded', () {
      final store = MemoryDeviceStore()
        ..write(_key, ['Projects', 'Projects/Native app', 'Journal']);
      SidebarState(store)
        ..loadExpanded('/vault')
        ..forget('Projects.md');
      expect(store.read(_key), ['Journal']);
    });

    test('a bin put back elsewhere unfolds its pages there again', () {
      final store = MemoryDeviceStore()
        ..write(_key, ['Projects', 'Projects/Native app', 'Journal']);
      final state = SidebarState(store)..loadExpanded('/vault');
      state.forget('Projects.md')('Archive/Projects.md');
      expect(
        store.read(_key),
        unorderedEquals(['Journal', 'Archive/Projects', 'Archive/Projects/Native app']),
      );
      expect(state.isExpanded('Projects'), isFalse);
    });
  });

  group('in the shell', () {
    testWidgets('a page kept unfolded shows its sub-pages at launch', (tester) async {
      await pumpShell(
        tester,
        backend: FakeBackend(device: MemoryDeviceStore()..write(_key, ['Projects'])),
      );
      expect(_inSidebar('Native app'), findsOneWidget);
    });

    testWidgets('an unfolded page moved stays unfolded at its new place', (tester) async {
      final fake = await pumpShell(
        tester,
        backend: FakeBackend(device: MemoryDeviceStore()..write(_key, ['Projects'])),
      );
      await shellWorkspace(tester).movePage('Projects.md', parent: 'Reading list.md');
      await tester.pumpAndSettle();

      expect(_inSidebar('Native app'), findsOneWidget);
      expect(fake.device.read(_key), containsAll(['Reading list/Projects', 'Reading list']));
      expect(fake.device.read(_key), isNot(contains('Projects')));
    });

    testWidgets('an unfolded page moved to the Bin is no longer kept unfolded', (tester) async {
      final fake = await pumpShell(
        tester,
        backend: FakeBackend(device: MemoryDeviceStore()..write(_key, ['Projects', 'Journal'])),
      );
      await shellWorkspace(tester).binPage('Projects.md');
      await tester.pumpAndSettle();

      expect(fake.device.read(_key), ['Journal']);
    });
  });
}
