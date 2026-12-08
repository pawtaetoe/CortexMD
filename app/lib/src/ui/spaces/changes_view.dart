// A space's Recent changes (docs/03 §4; docs/06 §8): the newest versions, 50 at a time, who
// made each (a person, their agent, or sync) and when. A row unfolds its diff; Open page
// opens it.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/spaces.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../motion.dart';
import '../pressable.dart';
import '../tokens.dart';
import '../views/simple_views.dart';

class ChangesView extends StatefulWidget {
  const ChangesView({super.key, required this.workspace, required this.slug, required this.name});

  final Workspace workspace;
  final String slug;
  final String name;

  @override
  State<ChangesView> createState() => _ChangesViewState();
}

class _ChangesViewState extends State<ChangesView> {
  final _changes = <SpaceChange>[];
  var _loading = true;
  var _more = false;
  String? _failure;

  // A page of changes from the server.
  static const _page = 50;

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
      final before = _changes.isEmpty ? null : _changes.last.commit;
      final found = await widget.workspace.backend.spaceChanges(widget.slug, before: before);
      if (!mounted) return;
      setState(() {
        _changes.addAll(found);
        _more = found.length >= _page;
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
    return ViewColumn(
      title: 'Changes in ${widget.name}',
      children: [
        if (_changes.isEmpty && !_loading && _failure == null)
          Text('No changes yet. Edits by members and their agents show here.', style: words),
        for (final change in _changes)
          _ChangeRow(
            key: ValueKey('${change.commit}${change.path}'),
            change: change,
            workspace: widget.workspace,
          ),
        if (_failure != null) ...[
          Text(_failure!, style: words.copyWith(color: palette.error)),
          const SizedBox(height: Space.sm),
          Align(
            alignment: Alignment.centerLeft,
            child: LabelButton('Try again', onPressed: _load),
          ),
        ],
        if (_more && !_loading)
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

String _who(SpaceChange change) => switch (change.actor) {
  'agent' => '${change.name.isEmpty ? change.user : change.name}’s agent',
  'sync' => 'Sync',
  _ => change.name.isEmpty ? change.user : change.name,
};

class _ChangeRow extends StatefulWidget {
  const _ChangeRow({super.key, required this.change, required this.workspace});

  final SpaceChange change;
  final Workspace workspace;

  @override
  State<_ChangeRow> createState() => _ChangeRowState();
}

class _ChangeRowState extends State<_ChangeRow> {
  Future<ChangeDiff>? _diff;

  SpaceChange get _change => widget.change;

  String get _title {
    final known = widget.workspace.sidebar.titleOf(_change.path);
    return known ?? _change.path.split(RegExp('[/:]')).last.replaceFirst(RegExp(r'\.md$'), '');
  }

  void _toggle() => setState(() {
    _diff = _diff == null
        ? widget.workspace.backend.spaceChangeDiff(_change.path, _change.commit)
        : null;
  });

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final at = DateTime.fromMillisecondsSinceEpoch(_change.at * 1000);
    final words = MaterialLocalizations.of(context);
    final when =
        '${words.formatMediumDate(at)}, ${words.formatTimeOfDay(TimeOfDay.fromDateTime(at))}';
    final open = _diff != null;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Pressable(
          onPressed: _toggle,
          label:
              '$_title, changed by ${_who(_change)}, $when. ${open ? 'Hide' : 'Show'} the change',
          child: ExcludeSemantics(
            child: Row(
              children: [
                AnimatedRotation(
                  turns: open ? 0.25 : 0,
                  duration: Motion.reduced(context) ? Duration.zero : Motion.colour,
                  child: Icon(Icons.chevron_right, size: 16, color: palette.faint),
                ),
                const SizedBox(width: Space.xs),
                Expanded(
                  child: Text(
                    _title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: Font.ui,
                      fontWeight: FontWeight.w500,
                      color: palette.text,
                    ),
                  ),
                ),
                Text(
                  '${_who(_change)}, $when',
                  style: TextStyle(fontSize: Font.small, color: palette.muted),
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
                if (snapshot.hasError) {
                  return Text(
                    'Couldn’t read the change. ${failureWords(snapshot.error!)}',
                    style: TextStyle(fontSize: Font.ui, color: palette.error),
                  );
                }
                final diff = snapshot.data;
                if (diff == null) return const SizedBox(height: 24);
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (diff.made || diff.deleted)
                      Text(
                        diff.made ? 'Made this page.' : 'Deleted this page.',
                        style: TextStyle(fontSize: Font.small, color: palette.muted),
                      ),
                    for (final hunk in diff.hunks) _Hunk(lines: hunk),
                    const SizedBox(height: Space.sm),
                    if (!diff.deleted)
                      Align(
                        alignment: Alignment.centerLeft,
                        child: LabelButton(
                          'Open page',
                          onPressed: () => widget.workspace.openPage(_change.path, _title),
                        ),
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

class _Hunk extends StatelessWidget {
  const _Hunk({required this.lines});

  final List<DiffLine> lines;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      margin: const EdgeInsets.only(top: Space.xs),
      decoration: BoxDecoration(
        color: palette.codeFill,
        borderRadius: BorderRadius.circular(Space.radiusSm),
        border: Border.all(color: palette.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final line in lines)
            Container(
              color: switch (line.kind) {
                'added' => palette.ok.withAlpha(36),
                'removed' => palette.error.withAlpha(30),
                _ => null,
              },
              padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 1),
              child: Text(
                '${switch (line.kind) {
                  'added' => '+ ',
                  'removed' => '- ',
                  _ => '  ',
                }}${line.text}',
                style: TextStyle(
                  fontSize: Font.small,
                  height: 1.5,
                  fontFamily: Font.mono,
                  fontFamilyFallback: Font.monoFallback,
                  color: palette.text,
                ),
              ),
            ),
        ],
      ),
    );
  }
}
