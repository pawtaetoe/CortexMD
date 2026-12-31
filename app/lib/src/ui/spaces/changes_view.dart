// A space's Recent changes (docs/03 §4; docs/06 §8): the newest versions, 50 at a time, who
// made each (a person, their agent, or sync) and when. A row unfolds its diff; Open page
// opens it. A calendar's Activity lists its changes with the same rows.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/spaces.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../diff_hunk.dart';
import '../kit/app_progress.dart';
import '../kit/hands.dart';
import '../page/hands_line.dart';
import '../kit/motion.dart';
import '../kit/pressable.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import '../views/simple_views.dart';

class ChangesView extends StatelessWidget {
  const ChangesView({super.key, required this.workspace, required this.slug, required this.name});

  final Workspace workspace;
  final String slug;
  final String name;

  @override
  Widget build(BuildContext context) => ViewColumn(
    title: 'Changes in $name',
    children: [
      ChangeList(
        workspace: workspace,
        read: (before) => workspace.backend.spaceChanges(slug, before: before),
        empty: 'No changes yet. Edits by members and their agents show here.',
      ),
    ],
  );
}

// Changes read by `read` a page at a time, newest first, each page past the last commit shown;
// `empty` says why there are none. A page can hold fewer than 50 changes while older ones
// remain, as the server ends a page before a commit that doesn't fit, so only an empty page
// ends the list.
class ChangeList extends StatefulWidget {
  const ChangeList({
    super.key,
    required this.workspace,
    required this.read,
    required this.empty,
    this.diffs = true,
  });

  final Workspace workspace;
  final Future<List<SpaceChange>> Function(String? before) read;
  final String empty;
  // Rows unfold their diff; see ChangeRow.
  final bool diffs;

  @override
  State<ChangeList> createState() => _ChangeListState();
}

class _ChangeListState extends State<ChangeList> {
  final _changes = <SpaceChange>[];
  var _loading = true;
  var _more = false;
  String? _failure;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    setState(() {
      _loading = true;
      _failure = null;
    });
    try {
      final found = await widget.read(_changes.lastOrNull?.commit);
      if (!mounted) return;
      setState(() {
        _changes.addAll(found);
        _more = found.isNotEmpty;
        _loading = false;
      });
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _loading = false;
          _failure = 'Couldn’t list the changes. ${failureWords(error)}';
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final words = viewWords(palette);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        if (_changes.isEmpty && _loading) const Skeleton(label: 'Reading changes', rows: 4),
        if (_changes.isEmpty && !_loading && _failure == null) Text(widget.empty, style: words),
        for (final change in _changes)
          ChangeRow(
            key: ValueKey('${change.commit}${change.path}'),
            change: change,
            workspace: widget.workspace,
            diffs: widget.diffs,
          ),
        if (_failure != null) ...[
          Text(_failure!, style: words.copyWith(color: palette.error)),
          const SizedBox(height: Space.sm),
          Align(
            alignment: Alignment.centerLeft,
            child: LabelButton('Try again', onPressed: _load),
          ),
        ],
        if (_changes.isNotEmpty && _loading)
          const Padding(
            padding: EdgeInsets.only(top: Space.md),
            child: Align(
              alignment: Alignment.centerLeft,
              child: AppProgress.spinner(label: 'Reading older changes'),
            ),
          ),
        if (_more && !_loading && _failure == null)
          Padding(
            padding: const EdgeInsets.only(top: Space.md),
            child: Align(
              alignment: Alignment.centerLeft,
              child: LabelButton('Show older changes', onPressed: _load),
            ),
          ),
      ],
    );
  }
}

// Who made `change`: a person, their agent, a synced device or another app.
String whoChanged(SpaceChange change) {
  final person = change.name.isEmpty ? change.user : change.name;
  return change.actor == 'agent' ? '$person’s agent' : otherHand(change.actor) ?? person;
}

// One change: its page, who and when. With `diffs` it unfolds what changed, as only a
// space's pages have their versions on the server; without, it opens the page.
class ChangeRow extends StatefulWidget {
  const ChangeRow({super.key, required this.change, required this.workspace, this.diffs = true});

  final SpaceChange change;
  final Workspace workspace;
  final bool diffs;

  @override
  State<ChangeRow> createState() => _ChangeRowState();
}

class _ChangeRowState extends State<ChangeRow> {
  Future<ChangeDiff>? _diff;

  SpaceChange get _change => widget.change;

  String get _title {
    final known = widget.workspace.sidebar.titleOf(_change.path);
    return known ?? _change.path.split(RegExp('[/:]')).last.replaceFirst(RegExp(r'\.md$'), '');
  }

  Future<ChangeDiff> _read() =>
      widget.workspace.backend.spaceChangeDiff(_change.path, _change.commit);

  void _toggle() => setState(() {
    _diff = _diff == null ? _read() : null;
  });

  void _retry() => setState(() {
    _diff = _read();
  });

  void _openPage() => widget.workspace.openPage(_change.path, _title);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final at = DateTime.fromMillisecondsSinceEpoch(_change.at * 1000);
    final words = MaterialLocalizations.of(context);
    final when =
        '${words.formatMediumDate(at)}, ${words.formatTimeOfDay(TimeOfDay.fromDateTime(at))}';
    final open = _diff != null;
    final who = whoChanged(_change);
    final mark = switch (_change.actor) {
      'agent' => const AgentMark(),
      'human' => PersonMark(name: who),
      _ => null,
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Pressable(
          onPressed: widget.diffs ? _toggle : _openPage,
          label: widget.diffs
              ? '$_title, changed by $who, $when. ${open ? 'Hide' : 'Show'} the change'
              : '$_title, changed by $who, $when. Open the page',
          child: ExcludeSemantics(
            child: Row(
              children: [
                if (widget.diffs)
                  AnimatedRotation(
                    turns: open ? 0.25 : 0,
                    duration: Motion.reduced(context) ? Duration.zero : Motion.colour,
                    child: Icon(AppIcons.openRow, size: 16, color: palette.faint),
                  )
                else
                  Icon(AppIcons.page, size: 16, color: palette.faint),
                const SizedBox(width: Space.xs),
                // Who and when go under the title where they don't fit beside it.
                Expanded(
                  child: Wrap(
                    alignment: WrapAlignment.spaceBetween,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    spacing: Space.md,
                    children: [
                      Text(
                        _title,
                        style: TextStyle(
                          fontSize: Font.ui,
                          fontWeight: FontWeight.w500,
                          color: palette.text,
                        ),
                      ),
                      HandWords(
                        mark: mark,
                        // Without a mark the words open the line, so take a capital.
                        words: mark == null
                            ? '${who[0].toUpperCase()}${who.substring(1)}, $when'
                            : '$who, $when',
                        style: TextStyle(fontSize: Font.small, color: palette.muted),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
        if (open)
          Padding(
            padding: const EdgeInsets.fromLTRB(Space.xl, Space.xs, 0, Space.md),
            child: FutureBuilder<ChangeDiff>(
              future: _diff,
              builder: (context, snapshot) {
                // A new future after Try again keeps the old error until it settles.
                if (snapshot.connectionState != ConnectionState.done) {
                  return const Align(
                    alignment: Alignment.centerLeft,
                    child: AppProgress.spinner(label: 'Loading change'),
                  );
                }
                if (snapshot.hasError) {
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        'Couldn’t read the change. ${failureWords(snapshot.error!)}',
                        style: TextStyle(fontSize: Font.ui, color: palette.error),
                      ),
                      const SizedBox(height: Space.sm),
                      LabelButton('Try again', onPressed: _retry),
                    ],
                  );
                }
                final diff = snapshot.data!;
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (diff.made || diff.deleted)
                      Text(
                        // A member can't read a deleted page, so its deletion has no text before.
                        diff.deleted ? 'Deleted this page.' : 'Made this page.',
                        style: TextStyle(fontSize: Font.small, color: palette.muted),
                      ),
                    for (final hunk in diff.hunks) DiffHunk(lines: hunk),
                    const SizedBox(height: Space.sm),
                    if (!diff.deleted)
                      Align(
                        alignment: Alignment.centerLeft,
                        child: LabelButton('Open page', onPressed: _openPage),
                      ),
                  ],
                );
              },
            ),
          ),
      ],
    );
  }
}
