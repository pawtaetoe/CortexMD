// What a space's owner changes from its ⋯ menu (docs/06 §6; React's SpaceSheets): its name,
// what members' agents may do, a new owner, and deleting it. Each says what it did or why
// it couldn't; the sidebar reads the spaces again after.
import '../core/backend.dart';
import '../rust/api/spaces.dart';
import 'page_paths.dart';
import 'tabs_state.dart';
import 'workspace.dart';

// What members' agents may do in a space, in the menu's order (docs/06 §4).
const agentAccessChoices = [
  ('read_write', 'Agents: read and write'),
  ('read_only', 'Agents: read only'),
  ('none', 'Agents: none'),
];

extension SpaceActions on Workspace {
  // Whether it worked; a failure is said.
  Future<bool> renameSpace(SpaceInfo space, String name) => _change(
    () => backend.renameSpace(space.slug, name),
    done: 'Renamed ${space.name} to $name.',
    failed: 'Couldn’t rename ${space.name}.',
  );

  Future<bool> setSpaceAgents(SpaceInfo space, String agents) => _change(
    () => backend.setSpaceAgents(space.slug, agents),
    done: switch (agents) {
      'read_write' => 'Agents can now read and write in ${space.name}.',
      'read_only' => 'Agents can now only read ${space.name}.',
      _ => 'Agents can no longer reach ${space.name}.',
    },
    failed: 'Couldn’t change agent access for ${space.name}.',
  );

  Future<bool> transferSpace(SpaceInfo space, SpaceMember member) => _change(
    () => backend.transferSpace(space.slug, member.user),
    done: '${member.name} now owns ${space.name}. You can still edit its pages.',
    failed: 'Couldn’t hand ${space.name} to ${member.name}.',
  );

  // Its tabs close as it goes.
  Future<bool> deleteSpace(SpaceInfo space) async {
    final done = await _change(
      () => backend.deleteSpace(space.slug),
      done: 'Deleted ${space.name}.',
      failed: 'Couldn’t delete ${space.name}.',
    );
    if (!done) return false;
    final side = 'space:${space.slug}';
    for (final tab in [...tabs.tabs.value]) {
      final target = tab.target.value;
      if (target is PageTarget && sideOf(target.path) == side) tabs.close(tab.id);
    }
    return true;
  }

  Future<bool> _change(
    Future<void> Function() change, {
    required String done,
    required String failed,
  }) async {
    try {
      await change();
    } on Object catch (error) {
      notices.error('$failed ${failureWords(error)}');
      return false;
    }
    await refreshTrees();
    notices.say(done);
    return true;
  }
}
