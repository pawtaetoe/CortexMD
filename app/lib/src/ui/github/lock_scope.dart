// The read-only lock over a section's views (github-lock plan): the one bar above a list, and
// controls that act on whichever of the section's repositories the filter reads.
import 'package:flutter/material.dart';

import '../../state/section_scope.dart';
import '../../state/workspace.dart';
import '../kit/menu_button.dart';
import '../kit/motion.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'lock_parts.dart';

// The one lock bar over a section's views, for the repositories its filter reads now.
class SectionLockBar extends StatelessWidget {
  const SectionLockBar({super.key, required this.workspace, required this.scope});

  final Workspace workspace;
  final SectionScope scope;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([scope.repo, scope.repos]),
    builder: (context, _) => LockBar(workspace: workspace, repos: scope.reads),
  );
}

// Rebuilds `builder` with whether any repository the section's filter reads takes writes now.
class WhenScopeEditable extends StatelessWidget {
  const WhenScopeEditable({
    super.key,
    required this.workspace,
    required this.scope,
    required this.builder,
  });

  final Workspace workspace;
  final SectionScope scope;
  final Widget Function(BuildContext context, bool editable) builder;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([scope.repo, scope.repos, workspace.repoLocks.states]),
    builder: (context, _) =>
        builder(context, scope.reads.any((repo) => workspace.repoLocks.editable(repo))),
  );
}

// A text-link or icon write, faded and off with the reason while `repo` is read only.
class LockedPressable extends StatelessWidget {
  const LockedPressable({
    super.key,
    required this.workspace,
    required this.repo,
    required this.label,
    required this.onPressed,
    required this.child,
  });

  final Workspace workspace;
  final String? repo;
  final String label;
  final VoidCallback? onPressed;
  final Widget child;

  @override
  Widget build(BuildContext context) => WhenEditable(
    workspace: workspace,
    repo: repo,
    builder: (context, editable) => lockedTip(
      editable: editable,
      child: AnimatedOpacity(
        duration: Motion.colourFor(context),
        opacity: editable ? 1 : 0.45,
        child: Pressable(
          label: editable ? label : '$label, read only',
          onPressed: editable ? onPressed : null,
          child: child,
        ),
      ),
    ),
  );
}

// A menu button that opens its choices only while `repo` takes writes.
class LockedMenuButton extends StatelessWidget {
  const LockedMenuButton(
    this.label, {
    super.key,
    required this.workspace,
    required this.repo,
    required this.entries,
    this.name,
  });

  final String label;
  final Workspace workspace;
  final String? repo;
  final List<MenuItem?> entries;
  final String? name;

  @override
  Widget build(BuildContext context) => WhenEditable(
    workspace: workspace,
    repo: repo,
    builder: (context, editable) => lockedTip(
      editable: editable,
      child: MenuButton(label, name: name, enabled: editable, entries: entries),
    ),
  );
}

// A switch that turns only while `repo` takes writes.
class LockedSwitch extends StatelessWidget {
  const LockedSwitch({
    super.key,
    required this.workspace,
    required this.repo,
    required this.value,
    required this.onChanged,
  });

  final Workspace workspace;
  final String? repo;
  final bool value;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) => WhenEditable(
    workspace: workspace,
    repo: repo,
    builder: (context, editable) => lockedTip(
      editable: editable,
      child: Switch(
        value: value,
        activeTrackColor: Palette.of(context).accentFill,
        onChanged: editable ? onChanged : null,
      ),
    ),
  );
}

// The repository a form starts on: `chosen` if the filter named one, else the first of `repos`
// that takes writes.
String? startRepo(Workspace workspace, List<String> repos, String? chosen) =>
    chosen ?? repos.where(workspace.repoLocks.editable).firstOrNull ?? repos.firstOrNull;

// Why a form's button is off, in a line that opens and closes without a jump.
class ReadOnlyNote extends StatelessWidget {
  const ReadOnlyNote({super.key, required this.workspace, required this.repo});

  final Workspace workspace;
  final String? repo;

  @override
  Widget build(BuildContext context) => WhenEditable(
    workspace: workspace,
    repo: repo,
    builder: (context, editable) => AnimatedSize(
      duration: Motion.switchFor(context),
      curve: Motion.curve,
      alignment: Alignment.topLeft,
      child: editable || repo == null
          ? const SizedBox(width: double.infinity)
          : Padding(
              padding: const EdgeInsets.only(top: Space.sm),
              child: Semantics(
                liveRegion: true,
                child: Text(
                  '$repo is read only. Unlock it to make changes.',
                  style: TextStyle(fontSize: Font.small, color: Palette.of(context).muted),
                ),
              ),
            ),
    ),
  );
}
