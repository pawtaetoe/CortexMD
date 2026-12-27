// A repository's admin screens (docs/04 §5): secrets, variables, collaborators, rulesets,
// Actions runs, webhooks, deploy keys and settings, each read when shown. On a phone they
// wait behind an unlock that lasts 5 minutes; on desktop they never lock. Every change
// that can't be undone asks first, naming what changes.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../core/presence.dart';
import '../../rust/api/github_admin.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/choice_strip.dart';
import '../kit/flip_column.dart';
import '../layout.dart';
import '../kit/motion.dart';
import '../kit/pressable.dart';
import '../kit/scroll_away_header.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';
import 'admin_access.dart';
import 'admin_actions.dart';
import 'admin_secrets.dart';
import 'admin_settings.dart';
import 'lock_parts.dart';

enum AdminArea {
  secrets('Secrets', Icons.key_outlined),
  variables('Variables', Icons.data_object),
  collaborators('Collaborators', Icons.group_outlined),
  rulesets('Rulesets', Icons.rule),
  actions('Actions', Icons.play_circle_outline),
  webhooks('Webhooks', Icons.webhook),
  deployKeys('Deploy keys', Icons.vpn_key_outlined),
  settings('Settings', Icons.tune);

  const AdminArea(this.label, this.icon);

  final String label;
  final IconData icon;
}

// Runs an admin call, then says what it did or why it couldn't; true when it ran.
Future<bool> adminAct(Workspace workspace, Future<void> Function() call, String done) async {
  try {
    await call();
    workspace.notices.say(done);
    return true;
  } on Object catch (error) {
    workspace.notices.error(failureWords(error));
    return false;
  }
}

class AdminView extends StatefulWidget {
  const AdminView({super.key, required this.workspace, required this.repo});

  final Workspace workspace;
  final String repo;

  @override
  State<AdminView> createState() => _AdminViewState();
}

class _AdminViewState extends State<AdminView> with Loads<AdminView, AdminSettings> {
  final _area = ValueNotifier(AdminArea.secrets);
  // Keeps what is typed as a resize moves the areas from beside it to above it.
  final _chosen = GlobalKey();
  var _unlocking = false;

  @override
  Future<AdminSettings> load() => widget.workspace.backend.repoAdmin.settings();

  @override
  void dispose() {
    _area.dispose();
    super.dispose();
  }

  Future<void> _unlock() async {
    setState(() => _unlocking = true);
    try {
      final present = await widget.workspace.confirmPresence();
      await widget.workspace.backend.repoAdmin.unlock(present: present);
      await reload();
    } on PresenceUnavailable catch (error) {
      widget.workspace.notices.error(error.message);
    } on Object catch (error) {
      widget.workspace.notices.error(failureWords(error));
    } finally {
      if (mounted) setState(() => _unlocking = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final admin = loaded;
    final side = EdgeInsets.symmetric(horizontal: viewSide(context));
    return ScrollAwayHeader(
      header: Padding(
        padding: side.copyWith(top: Space.xl),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Semantics(
              header: true,
              child: Text(
                widget.repo,
                style: TextStyle(
                  fontSize: Font.title - 6,
                  fontWeight: FontWeight.w600,
                  letterSpacing: -0.5,
                  color: palette.text,
                ),
              ),
            ),
            if (admin?.login != null)
              Text(
                'Managing as ${admin!.login}',
                style: TextStyle(fontSize: Font.small, color: palette.muted),
              ),
            const SizedBox(height: Space.lg),
            LockBar(workspace: widget.workspace, repos: [widget.repo]),
            ...loadState(context),
          ],
        ),
      ),
      body: Padding(
        padding: side,
        child: admin == null
            ? const SizedBox.shrink()
            : admin.token == 'none'
            ? _Gate(
                words: 'Add an admin key in Settings → Advanced to manage repositories.',
                action: 'Open Settings',
                onAction: widget.workspace.openSettings,
              )
            : admin.locked
            ? _Gate(
                words: 'Unlock to manage repositories. It stays unlocked for 5 minutes.',
                action: 'Unlock',
                busy: _unlocking,
                onAction: _unlock,
              )
            : LayoutBuilder(builder: _areas),
      ),
    );
  }

  // The areas to pick from and the one chosen: a column beside it, or a strip above on a phone
  // and where the column would leave the area too narrow to read.
  Widget _areas(BuildContext context, BoxConstraints box) {
    final chosen = ValueListenableBuilder<AdminArea>(
      key: _chosen,
      valueListenable: _area,
      builder: (context, area, _) => AnimatedSwitcher(
        duration: Motion.switchFor(context),
        switchInCurve: Motion.curve,
        switchOutCurve: Motion.curve,
        child: KeyedSubtree(key: ValueKey(area), child: _areaView(area)),
      ),
    );
    final beside = box.maxWidth - _AreaList.width - Space.xl;
    if (isPhone(context) || beside < ems(context, _leastAreaEms)) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _AreaStrip(area: _area),
          const SizedBox(height: Space.md),
          // A short area stays under the strip.
          Expanded(
            child: Align(alignment: Alignment.topCenter, child: chosen),
          ),
        ],
      );
    }
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        _AreaList(area: _area),
        const SizedBox(width: Space.xl),
        Expanded(child: chosen),
      ],
    );
  }

  Widget _areaView(AdminArea area) {
    final workspace = widget.workspace;
    final repo = widget.repo;
    return switch (area) {
      AdminArea.secrets => SecretsArea(workspace: workspace, repo: repo),
      AdminArea.variables => VariablesArea(workspace: workspace, repo: repo),
      AdminArea.collaborators => CollaboratorsArea(workspace: workspace, repo: repo),
      AdminArea.rulesets => RulesetsArea(workspace: workspace, repo: repo),
      AdminArea.actions => ActionsArea(workspace: workspace, repo: repo),
      AdminArea.webhooks => WebhooksArea(workspace: workspace, repo: repo),
      AdminArea.deployKeys => DeployKeysArea(workspace: workspace, repo: repo),
      AdminArea.settings => RepoSettingsArea(workspace: workspace, repo: repo),
    };
  }
}

// The least width of an area beside the column that picks it.
const _leastAreaEms = 20.0;

// The areas where there is no room for a column: a strip that scrolls sideways.
class _AreaStrip extends StatelessWidget {
  const _AreaStrip({required this.area});

  final ValueNotifier<AdminArea> area;

  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    scrollDirection: Axis.horizontal,
    child: ValueListenableBuilder<AdminArea>(
      valueListenable: area,
      builder: (context, chosen, _) => ChoiceStrip<AdminArea>(
        label: 'Area',
        values: AdminArea.values,
        nameOf: (each) => each.label,
        chosen: chosen,
        onChosen: (each) => area.value = each,
      ),
    ),
  );
}

class _AreaList extends StatelessWidget {
  const _AreaList({required this.area});

  static const width = 180.0;

  final ValueNotifier<AdminArea> area;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    // Scrolls by itself in a window shorter than the column.
    return SizedBox(
      width: width,
      child: SingleChildScrollView(
        child: ValueListenableBuilder<AdminArea>(
          valueListenable: area,
          builder: (context, chosen, _) => Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final each in AdminArea.values)
                Semantics(
                  selected: each == chosen,
                  child: Pressable(
                    selected: each == chosen,
                    fill: each == chosen ? palette.selected : null,
                    onPressed: () => area.value = each,
                    padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.sm),
                    child: Row(
                      children: [
                        Icon(
                          each.icon,
                          size: 16,
                          color: each == chosen ? palette.text : palette.muted,
                        ),
                        const SizedBox(width: Space.sm),
                        Expanded(
                          child: Text(
                            each.label,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: Font.ui,
                              fontWeight: each == chosen ? FontWeight.w600 : FontWeight.w400,
                              color: palette.text,
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Gate extends StatelessWidget {
  const _Gate({
    required this.words,
    required this.action,
    required this.onAction,
    this.busy = false,
  });

  final String words;
  final String action;
  final VoidCallback onAction;
  final bool busy;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Align(
      alignment: const Alignment(0, -0.5),
      child: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(Icons.lock_outline, size: 28, color: palette.faint),
            const SizedBox(height: Space.md),
            Text(
              words,
              textAlign: TextAlign.center,
              style: TextStyle(fontSize: Font.body, height: 1.5, color: palette.muted),
            ),
            const SizedBox(height: Space.lg),
            LabelButton(action, tone: ButtonTone.primary, busy: busy, onPressed: onAction),
          ],
        ),
      ),
    );
  }
}

// An area's heading and what it's for, then its rows.
class AreaColumn extends StatelessWidget {
  const AreaColumn({super.key, required this.title, required this.note, required this.children});

  final String title;
  final String note;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    // Its own Material, so check tiles' ink shows over the page's fill.
    return Material(type: MaterialType.transparency, child: _list(palette));
  }

  // One column, not a lazy list, so the rows below a section opening slide down.
  Widget _list(Palette palette) {
    return SingleChildScrollView(
      padding: const EdgeInsets.only(bottom: viewBottomRoom),
      child: FlipColumn(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Semantics(
            header: true,
            child: Text(
              title,
              style: TextStyle(
                fontSize: Font.body + 2,
                fontWeight: FontWeight.w600,
                color: palette.text,
              ),
            ),
          ),
          const SizedBox(height: Space.xs),
          Text(
            note,
            style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
          ),
          const SizedBox(height: Space.md),
          ...children,
        ],
      ),
    );
  }
}

// Fields side by side with their button at the end, for adding a row; on a phone and in a
// narrow area, one under the other, each across the width.
class AddRow extends StatelessWidget {
  const AddRow({super.key, required this.children});

  // The fields may be wrapped in Expanded to share a row's width; a column drops that.
  final List<Widget> children;

  // The narrowest row, in ems of its text, that keeps the fields side by side.
  static const _sideBySideEms = 28.0;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: Space.lg),
    child: LayoutBuilder(
      builder: (context, box) {
        final stacked = isPhone(context) || box.maxWidth < ems(context, _sideBySideEms);
        return Flex(
          direction: stacked ? Axis.vertical : Axis.horizontal,
          crossAxisAlignment: stacked ? CrossAxisAlignment.stretch : CrossAxisAlignment.end,
          children: [
            for (final (at, child) in children.indexed) ...[
              if (at > 0) SizedBox(width: stacked ? 0 : Space.sm, height: stacked ? Space.sm : 0),
              stacked && child is Expanded ? child.child : child,
            ],
          ],
        );
      },
    ),
  );
}

// An area's empty list, in words.
class NoneYet extends StatelessWidget {
  const NoneYet(this.words, {super.key});

  final String words;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: Space.sm),
    child: Text(
      words,
      style: TextStyle(fontSize: Font.ui, color: Palette.of(context).muted),
    ),
  );
}

// GitHub's ISO time as the reader's locale writes its date.
String isoDate(BuildContext context, String iso) {
  final parsed = DateTime.tryParse(iso);
  return parsed == null
      ? iso
      : MaterialLocalizations.of(context).formatMediumDate(parsed.toLocal());
}
