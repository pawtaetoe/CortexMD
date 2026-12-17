// The pieces a section's GitHub views share: the title row with its repository filter, the
// list's skeleton, setup, error and empty states, the Refresh button, and the pane that opens
// beside a list (a phone's takes the list's place). Each listens only to what it shows.
import 'package:flutter/material.dart';

import '../../state/section_scope.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../layout.dart';
import '../kit/motion.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';

// The title, the repository filter and the actions, then `options`, then `body`.
class SectionFrame extends StatelessWidget {
  const SectionFrame({
    super.key,
    required this.title,
    required this.filter,
    required this.actions,
    this.options,
    this.lock,
    required this.body,
  });

  final String title;
  final Widget filter;
  final List<Widget> actions;
  // The row of choices under the heading, such as which pull requests.
  final Widget? options;
  // The read-only lock's bar, just above the body.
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
    return Padding(
      padding: EdgeInsets.fromLTRB(viewSide(context), Space.xl, viewSide(context), 0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // A phone puts the repository and the actions under the title.
          if (isPhone(context)) ...[
            heading,
            const SizedBox(height: Space.sm),
            Wrap(
              spacing: Space.sm,
              runSpacing: Space.sm,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [filter, ...actions],
            ),
          ] else
            Row(
              children: [
                heading,
                const SizedBox(width: Space.md),
                // Takes the free space so the actions sit at the right edge; shortens,
                // never pushes them off the row, when names are long.
                Expanded(
                  child: Align(alignment: AlignmentDirectional.centerStart, child: filter),
                ),
                const SizedBox(width: Space.md),
                for (final action in actions) ...[action, const SizedBox(width: Space.sm)],
              ],
            ),
          const SizedBox(height: Space.md),
          ?options,
          const SizedBox(height: Space.sm),
          ?lock,
          Expanded(child: body),
        ],
      ),
    );
  }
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
                Icon(Icons.expand_more, size: 18, color: palette.muted),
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
    this.icon = Icons.adjust,
  });

  final String words;
  final String? action;
  final VoidCallback onAction;
  final IconData icon;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Align(
      alignment: const Alignment(0, -0.5),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 28, color: palette.faint),
          const SizedBox(height: Space.md),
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
            LabelButton(action!, onPressed: onAction),
          ],
        ],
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
    required this.emptyIcon,
    required this.row,
  });

  final Workspace workspace;
  final SectionList<T> list;
  // What screen readers say while it reads, such as "Reading pull requests".
  final String reading;
  // Why the list is empty, for the filters now.
  final String Function() empty;
  final IconData emptyIcon;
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
              icon: emptyIcon,
              action: inSettings ? 'Open Settings' : null,
              onAction: workspace.openSettings,
            ),
            ShownFailed(:final words) => EmptyNotice(
              words: words,
              icon: emptyIcon,
              action: 'Try again',
              onAction: list.retry,
            ),
            ShownReady(:final items) when items.isEmpty => EmptyNotice(
              words: empty(),
              icon: emptyIcon,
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

// A list with the item open beside it; a phone's open item takes the list's place.
class ListWithDetail extends StatelessWidget {
  const ListWithDetail({
    super.key,
    required this.selected,
    required this.list,
    required this.detail,
  });

  final ValueNotifier<String?> selected;
  final Widget list;
  final Widget Function(String selected) detail;

  @override
  Widget build(BuildContext context) {
    final phone = isPhone(context);
    return ValueListenableBuilder<String?>(
      valueListenable: selected,
      child: list,
      builder: (context, selected, list) {
        final open = selected == null ? null : detail(selected);
        if (phone) {
          return AnimatedSwitcher(duration: Motion.switchFor(context), child: open ?? list!);
        }
        return Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Expanded(child: list!),
            AnimatedSwitcher(
              duration: Motion.switchFor(context),
              switchInCurve: Motion.curve,
              switchOutCurve: Motion.curve,
              child: open ?? const SizedBox.shrink(),
            ),
          ],
        );
      },
    );
  }
}

// The raised card an open issue or pull request shows in, around whatever scrolls inside it.
class DetailShell extends StatelessWidget {
  const DetailShell({super.key, required this.label, required this.child, this.width = 420});

  // What screen readers call it, such as "Issue #12".
  final String label;
  final Widget child;
  final double width;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final phone = isPhone(context);
    return Container(
      // A phone's pane takes the listing's place, at its full width.
      width: phone ? null : width,
      margin: EdgeInsets.only(left: phone ? 0 : Space.md, bottom: Space.lg),
      decoration: BoxDecoration(
        color: palette.raised,
        borderRadius: BorderRadius.circular(Space.radius + 2),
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
