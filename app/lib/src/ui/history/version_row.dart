// One version in a page's History: when it was replaced and by whom. It unfolds the lines it and
// the page differ in, with Restore under them. They are read as it opens, and again each time the
// page is saved or changed while it is open, as the page now is the page as saved.
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/app.dart';
import '../../rust/api/spaces.dart';
import '../../state/page_store.dart';
import '../../state/workspace.dart';
import '../compared_lines.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/hands.dart';
import '../kit/motion.dart';
import '../kit/pressable.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import '../page/hands_line.dart';

// Lines drawn at first, and more at each ask, so a long page keeps the window quick and Restore
// near.
const _linesAtOnce = 200;

class VersionRow extends StatefulWidget {
  const VersionRow({
    super.key,
    required this.workspace,
    required this.path,
    required this.version,
    required this.when,
    required this.restoring,
    required this.onRestore,
    this.name,
  });

  final Workspace workspace;
  final String path;
  final PageVersion version;
  final String when;
  // The signed-in account, for the person's mark.
  final String? name;
  final bool restoring;
  // Answers whether it was restored; null while another version is.
  final Future<bool> Function()? onRestore;

  @override
  State<VersionRow> createState() => _VersionRowState();
}

class _VersionRowState extends State<VersionRow> with AutomaticKeepAliveClientMixin {
  late final ValueListenable<PageState> _page = widget.workspace.pages.watch(widget.path);
  final _header = FocusNode(debugLabel: 'Version');
  final _restoreFocus = FocusNode(debugLabel: 'Restore');
  // Null while closed.
  Future<List<List<DiffLine>>>? _changes;
  // The page's rev as last compared.
  String? _rev;
  var _shown = _linesAtOnce;

  // An open row stays as it is while scrolled out of sight.
  @override
  bool get wantKeepAlive => _changes != null;

  String? get _pageRev => switch (_page.value) {
    PageLoaded(:final doc) => doc.note.rev,
    _ => null,
  };

  @override
  void initState() {
    super.initState();
    _page.addListener(_pageChanged);
  }

  @override
  void dispose() {
    _page.removeListener(_pageChanged);
    _header.dispose();
    _restoreFocus.dispose();
    super.dispose();
  }

  void _pageChanged() {
    final rev = _pageRev;
    if (_changes != null && rev != null && rev != _rev) setState(_compare);
  }

  void _compare() {
    _rev = _pageRev;
    // One failing before the row is built again is still shown there.
    _changes = widget.workspace.backend.compareVersion(widget.path, widget.version.hash)..ignore();
  }

  void _toggle() {
    setState(() {
      _shown = _linesAtOnce;
      _changes == null ? _compare() : _changes = null;
    });
    updateKeepAlive();
  }

  // Restore goes once the page matches, so the focus moves to the row.
  Future<void> _restore() async {
    final restored = await widget.onRestore!();
    if (mounted && restored && _restoreFocus.hasFocus) _header.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final palette = Palette.of(context);
    final open = _changes != null;
    // The hand that replaced this version, not the one that wrote it.
    final actor = widget.version.actor;
    final (mark, who) = switch (actor) {
      'human' => (PersonMark(name: widget.name ?? 'You', label: 'You'), 'you'),
      'agent' => (const AgentMark(), 'your agent'),
      _ => (null, otherHand(actor)),
    };
    final replaced = who == null ? 'replaced' : 'replaced by $who';
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: Space.sm),
          child: Semantics(
            expanded: open,
            child: Pressable(
              onPressed: _toggle,
              focusNode: _header,
              label: '${widget.when}, $replaced',
              child: ExcludeSemantics(
                child: Row(
                  children: [
                    AnimatedRotation(
                      turns: open ? 0.25 : 0,
                      duration: Motion.colourFor(context),
                      child: Icon(AppIcons.openRow, size: 16, color: palette.faint),
                    ),
                    const SizedBox(width: Space.xs),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            widget.when,
                            style: TextStyle(fontSize: Font.ui, color: palette.text),
                          ),
                          HandWords(
                            mark: mark,
                            words: 'R${replaced.substring(1)}',
                            style: TextStyle(fontSize: Font.small, color: palette.muted),
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
        if (open)
          Padding(
            padding: const EdgeInsets.fromLTRB(Space.lg, Space.xs, Space.lg, Space.lg),
            child: FutureBuilder<List<List<DiffLine>>>(
              future: _changes,
              builder: (context, snapshot) => _body(palette, snapshot),
            ),
          ),
      ],
    );
  }

  Widget _body(Palette palette, AsyncSnapshot<List<List<DiffLine>>> snapshot) {
    // Lines read before stay until the page's change is compared.
    if (!snapshot.hasData && snapshot.connectionState != ConnectionState.done) {
      return const Skeleton(label: 'Comparing', rows: 4, lineHeight: 12);
    }
    if (snapshot.hasError) {
      return CompareFailed(
        'Couldn’t compare this version with the page. ${failureWords(snapshot.error!)}',
        onRetry: () => setState(_compare),
      );
    }
    final hunks = snapshot.data!;
    if (hunks.isEmpty) {
      return Semantics(
        liveRegion: true,
        child: Text('The same as the page now.', style: comparedWords(palette)),
      );
    }
    final hidden = hunks.fold(0, (lines, hunk) => lines + hunk.length) - _shown;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        ...comparedLines(palette, _firstLines(hunks, _shown), OtherText.version),
        const SizedBox(height: Space.sm),
        if (hidden > 0) ...[
          LabelButton(
            'Show more lines (${MaterialLocalizations.of(context).formatDecimal(hidden)} left)',
            onPressed: () => setState(() => _shown += _linesAtOnce),
          ),
          const SizedBox(height: Space.sm),
        ],
        _NotCompared(workspace: widget.workspace, path: widget.path),
        LabelButton(
          'Restore',
          focusNode: _restoreFocus,
          busy: widget.restoring,
          onPressed: widget.onRestore == null ? null : _restore,
        ),
      ],
    );
  }
}

// Says that text typed in the page isn't among its lines, while its save keeps failing.
class _NotCompared extends StatelessWidget {
  const _NotCompared({required this.workspace, required this.path});

  final Workspace workspace;
  final String path;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: workspace.pages.unsaved.failed,
    builder: (context, failed, _) => failed.any((page) => page.path == path)
        ? Padding(
            padding: const EdgeInsets.only(bottom: Space.sm),
            child: Text(
              'Your latest edits couldn’t be saved, so they aren’t in these lines.',
              style: comparedWords(Palette.of(context)),
            ),
          )
        : const SizedBox.shrink(),
  );
}

List<List<DiffLine>> _firstLines(List<List<DiffLine>> hunks, int count) {
  final shown = <List<DiffLine>>[];
  for (final hunk in hunks) {
    if (count <= 0) break;
    shown.add(hunk.sublist(0, math.min(count, hunk.length)));
    count -= hunk.length;
  }
  return shown;
}
