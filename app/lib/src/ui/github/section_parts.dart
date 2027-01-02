// The pieces a section's GitHub views share: the title row with its repository filter, the
// list's skeleton, setup, error and empty states, the Refresh button, and the pane that opens
// beside a list (a phone's takes the list's place). Each listens only to what it shows.
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../state/section_scope.dart';
import '../../state/settings_part.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../layout.dart';
import '../kit/motion.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/scroll_away_header.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';

// The title, the repository filter and the actions, then `options`, then `body`. On a phone, and
// in a window too short for both, the header scrolls away with the body's list.
class SectionFrame extends StatelessWidget {
  const SectionFrame({
    super.key,
    required this.title,
    required this.filter,
    required this.actions,
    this.main,
    this.options,
    this.lock,
    required this.body,
  });

  final String title;
  final Widget filter;
  final List<Widget> actions;
  // The action a phone puts beside the title; elsewhere it is the last of `actions`.
  final Widget? main;
  // The row of choices under the heading, such as which pull requests.
  final Widget? options;
  // The bars just above the body, such as the read-only lock's.
  final Widget? lock;
  final Widget body;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final heading = Semantics(
      header: true,
      child: Text(
        title,
        style: TextStyle(
          fontSize: Font.title - 6,
          fontWeight: FontWeight.w600,
          letterSpacing: -0.5,
          color: palette.text,
        ),
      ),
    );
    final side = EdgeInsets.symmetric(horizontal: viewSide(context));
    return ScrollAwayHeader(
      always: isPhone(context),
      header: Padding(
        padding: side.copyWith(top: Space.xl),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            // A phone puts the repository and the actions under the title.
            if (isPhone(context)) ...[
              _group(WrapAlignment.spaceBetween, [heading, ?main]),
              const SizedBox(height: Space.sm),
              _group(WrapAlignment.start, [filter, ...actions]),
            ] else
              // The actions sit at the right edge, on a line of their own where both don't fit.
              Wrap(
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: Space.md,
                runSpacing: Space.sm,
                children: [
                  Wrap(
                    spacing: Space.md,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: [heading, filter],
                  ),
                  _group(WrapAlignment.start, [...actions, ?main]),
                ],
              ),
            const SizedBox(height: Space.md),
            ?options,
            const SizedBox(height: Space.sm),
            ?lock,
          ],
        ),
      ),
      body: Padding(padding: side, child: body),
    );
  }

  static Widget _group(WrapAlignment alignment, List<Widget> children) => Wrap(
    alignment: alignment,
    spacing: Space.sm,
    runSpacing: Space.sm,
    crossAxisAlignment: WrapCrossAlignment.center,
    children: children,
  );
}

// The section's repository: its name when it links one, else a menu to filter by one. A view
// that reads one repository at a time (`allowAll` off) has no All entry.
class RepoFilter extends StatelessWidget {
  const RepoFilter({super.key, required this.scope, required this.onChoose, this.allowAll = true});

  final SectionScope scope;
  final ValueChanged<String?> onChoose;
  final bool allowAll;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final words = TextStyle(fontSize: Font.body, color: palette.muted);
    return ListenableBuilder(
      listenable: Listenable.merge([scope.repo, scope.repos]),
      builder: (context, _) {
        final repos = scope.repos.value;
        final repo = scope.repo.value;
        if (repos.isEmpty) return const SizedBox.shrink();
        // One repository needs no choosing; two or more get a filter.
        if (repos.length == 1) {
          return Text(repos.single, maxLines: 1, overflow: TextOverflow.ellipsis, style: words);
        }
        return Builder(
          builder: (context) => Pressable(
            label: 'Repository: ${repo ?? 'all'}',
            onPressed: () => showMenuFrom(context, [
              if (allowAll)
                MenuEntry('All repositories', () => onChoose(null), checked: repo == null),
              for (final each in repos)
                MenuEntry(each, () => onChoose(each), checked: each == repo),
            ]),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Flexible(
                  child: Text(
                    repo ?? 'All repositories',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: words,
                  ),
                ),
                Icon(AppIcons.dropdown, size: 18, color: palette.muted),
              ],
            ),
          ),
        );
      },
    );
  }
}

class RefreshButton extends StatefulWidget {
  const RefreshButton({super.key, required this.refresh});

  final Future<void> Function() refresh;

  @override
  State<RefreshButton> createState() => _RefreshButtonState();
}

class _RefreshButtonState extends State<RefreshButton> {
  var _busy = false;

  Future<void> _refresh() async {
    setState(() => _busy = true);
    await widget.refresh();
    if (mounted) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) => LabelButton('Refresh', busy: _busy, onPressed: _refresh);
}

// A list's setup, error or empty state: what to say, and the one thing to do about it.
class EmptyNotice extends StatelessWidget {
  const EmptyNotice({
    super.key,
    required this.words,
    required this.action,
    required this.onAction,
    this.failed = false,
  });

  final String words;
  final String? action;
  final VoidCallback onAction;
  // A failure: a Danger icon over the words, and a quiet way to try again.
  final bool failed;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Align(
      alignment: const Alignment(0, -0.5),
      child: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (failed) ...[
              Icon(AppIcons.error, size: 18, color: palette.error),
              const SizedBox(height: Space.sm),
            ],
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 420),
              child: Semantics(
                liveRegion: true,
                child: Text(
                  words,
                  textAlign: TextAlign.center,
                  style: TextStyle(fontSize: Font.body, height: 1.5, color: palette.muted),
                ),
              ),
            ),
            if (action != null) ...[
              const SizedBox(height: Space.lg),
              LabelButton(
                action!,
                tone: failed ? ButtonTone.quiet : ButtonTone.primary,
                onPressed: onAction,
              ),
            ],
          ],
        ),
      ),
    );
  }
}

// A section list's rows, or its skeleton while it reads, or why there are none.
class SectionListing<T> extends StatelessWidget {
  const SectionListing({
    super.key,
    required this.workspace,
    required this.list,
    required this.reading,
    required this.empty,
    required this.row,
  });

  final Workspace workspace;
  final SectionList<T> list;
  // What screen readers say while it reads, such as "Reading pull requests".
  final String reading;
  // Why the list is empty, for the filters now.
  final String Function() empty;
  final Widget Function(BuildContext context, T item) row;

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<Shown<T>>(
      valueListenable: list.shown,
      builder: (context, shown, _) => AnimatedSwitcher(
        duration: Motion.switchFor(context),
        switchInCurve: Motion.curve,
        switchOutCurve: Motion.curve,
        child: KeyedSubtree(
          key: ValueKey(shown.runtimeType),
          child: switch (shown) {
            ShownReading() => Skeleton(label: reading),
            ShownSetup(:final words, :final inSettings) => EmptyNotice(
              words: words,
              action: inSettings ? 'Open Settings' : null,
              onAction: () => workspace.openSettings(SettingsPart.github),
            ),
            ShownFailed(:final words) => EmptyNotice(
              words: words,
              failed: true,
              action: 'Try again',
              onAction: list.retry,
            ),
            ShownReady(:final items) when items.isEmpty => EmptyNotice(
              words: empty(),
              action: null,
              onAction: () {},
            ),
            ShownReady(:final items) => ListView.builder(
              padding: const EdgeInsets.only(bottom: Space.xxl),
              itemCount: items.length,
              itemBuilder: (context, at) => row(context, items[at]),
            ),
          },
        ),
      ),
    );
  }
}

// The least width of an open item beside its list.
const _leastItem = 420.0;
// The least width of that list: an icon, a number and a title that can be read.
const _leastListEms = 20.0;

// A list with the item open beside it. On a phone, and where the list would be too narrow to
// read, the open item takes the list's place until Close or Escape brings the list back as it
// was. Neither is made again as the window changes size, so what is typed stays.
class ListWithDetail extends StatefulWidget {
  const ListWithDetail({
    super.key,
    required this.selected,
    required this.list,
    required this.detail,
    this.detailWidth = _leastItem,
  });

  final ValueNotifier<String?> selected;
  final Widget list;
  final Widget Function(String selected) detail;
  // The open item's width where there is room; it narrows before it takes the list's place.
  final double detailWidth;

  @override
  State<ListWithDetail> createState() => _ListWithDetailState();
}

class _ListWithDetailState extends State<ListWithDetail> {
  // Holds the focus as the list and the open item replace each other, for Escape.
  final _focus = FocusNode(debugLabel: 'List with detail', skipTraversal: true);
  var _alone = false;

  @override
  void initState() {
    super.initState();
    widget.selected.addListener(_changed);
  }

  @override
  void didUpdateWidget(ListWithDetail old) {
    super.didUpdateWidget(old);
    if (old.selected == widget.selected) return;
    old.selected.removeListener(_changed);
    widget.selected.addListener(_changed);
  }

  @override
  void dispose() {
    widget.selected.removeListener(_changed);
    _focus.dispose();
    super.dispose();
  }

  void _changed() {
    if (_alone) _focus.requestFocus();
    setState(() {});
  }

  // Out of a field first, so that a half-written comment isn't dropped.
  void _escape() {
    final field = FocusManager.instance.primaryFocus?.context
        ?.findAncestorStateOfType<EditableTextState>();
    if (field == null) {
      widget.selected.value = null;
    } else {
      _focus.requestFocus();
    }
  }

  @override
  Widget build(BuildContext context) {
    final selected = widget.selected.value;
    final leastList = ems(context, _leastListEms);
    return LayoutBuilder(
      builder: (context, box) {
        final room = box.maxWidth - Space.md - leastList;
        _alone = isPhone(context) || room < _leastItem;
        final width = _alone ? box.maxWidth : math.min(widget.detailWidth, room);
        final hidden = selected != null && _alone;
        return CallbackShortcuts(
          bindings: {if (hidden) const SingleActivator(LogicalKeyboardKey.escape): _escape},
          child: Focus(
            focusNode: _focus,
            child: Stack(
              children: [
                Positioned.fill(
                  right: selected == null || _alone ? 0 : width + Space.md,
                  child: _Hidden(hidden: hidden, child: widget.list),
                ),
                Positioned(
                  top: 0,
                  bottom: 0,
                  right: 0,
                  width: width,
                  child: AnimatedSwitcher(
                    duration: Motion.switchFor(context),
                    switchInCurve: Motion.curve,
                    switchOutCurve: Motion.curve,
                    layoutBuilder: (current, previous) =>
                        Stack(fit: StackFit.expand, children: [...previous, ?current]),
                    child: selected == null ? const SizedBox.shrink() : widget.detail(selected),
                  ),
                ),
              ],
            ),
          ),
        );
      },
    );
  }
}

// `child` faded out and out of reach while `hidden`, keeping its state and its place.
class _Hidden extends StatelessWidget {
  const _Hidden({required this.hidden, required this.child});

  final bool hidden;
  final Widget child;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
    tween: Tween(end: hidden ? 0 : 1),
    duration: Motion.switchFor(context),
    curve: Motion.curve,
    builder: (context, shown, child) => Offstage(
      offstage: shown == 0,
      child: Opacity(opacity: shown, child: child),
    ),
    child: IgnorePointer(
      ignoring: hidden,
      child: ExcludeFocus(
        excluding: hidden,
        child: ExcludeSemantics(excluding: hidden, child: child),
      ),
    ),
  );
}

// The raised card an open issue or pull request shows in, around whatever scrolls inside it. It
// fills the width it is given.
class DetailShell extends StatelessWidget {
  const DetailShell({super.key, required this.label, required this.child});

  // What screen readers call it, such as "Issue #12".
  final String label;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      margin: const EdgeInsets.only(bottom: Space.lg),
      decoration: BoxDecoration(
        color: palette.raised,
        borderRadius: BorderRadius.circular(Space.radiusLg),
        border: Border.all(color: palette.border),
      ),
      child: Semantics(container: true, label: label, child: child),
    );
  }
}

// A card that scrolls its `children`, as an open issue does.
class DetailPanel extends StatelessWidget {
  const DetailPanel({super.key, required this.label, required this.children});

  final String label;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => DetailShell(
    label: label,
    child: ListView(padding: const EdgeInsets.all(Space.lg), children: children),
  );
}
