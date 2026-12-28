// The pages and files a question about held removals is about, by name, in a box that scrolls so
// the question's buttons stay in reach. The arrows, Page Up and Down, Home and End scroll it
// once Tab reaches it.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../state/held_removals.dart';
import '../state/page_paths.dart';
import '../state/workspace.dart';
import 'kit/motion.dart';
import 'kit/tokens.dart';

// The most of the window's height the box takes.
const _share = 0.28;

class HeldList extends StatefulWidget {
  const HeldList({super.key, required this.workspace, required this.held});

  final Workspace workspace;
  final HeldRemovals held;

  @override
  State<HeldList> createState() => _HeldListState();
}

class _HeldListState extends State<HeldList> {
  final _scroll = ScrollController();
  // Whether there is more than the box shows; Tab passes it by otherwise.
  var _scrolls = false;
  var _focused = false;

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  bool _measured(ScrollMetricsNotification sized) {
    final scrolls = sized.metrics.maxScrollExtent > 0;
    if (scrolls != _scrolls) setState(() => _scrolls = scrolls);
    return false;
  }

  void _scrollTo(double offset) => _scroll.position.moveTo(
    offset,
    duration: Motion.reduced(context) ? Duration.zero : Motion.reveal,
    curve: Motion.curve,
  );

  void _scrollBy(double windows) =>
      _scrollTo(_scroll.offset + windows * _scroll.position.viewportDimension);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final list = widget.held.list;
    // Said only of some: when it holds for all, the question's words say so.
    final marksOlder = list.any((file) => file.older) && list.any((file) => !file.older);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.arrowDown): () => _scrollBy(0.25),
        const SingleActivator(LogicalKeyboardKey.arrowUp): () => _scrollBy(-0.25),
        const SingleActivator(LogicalKeyboardKey.pageDown): () => _scrollBy(0.9),
        const SingleActivator(LogicalKeyboardKey.pageUp): () => _scrollBy(-0.9),
        const SingleActivator(LogicalKeyboardKey.home): () => _scrollTo(0),
        const SingleActivator(LogicalKeyboardKey.end): () =>
            _scrollTo(_scroll.position.maxScrollExtent),
      },
      child: FocusableActionDetector(
        enabled: _scrolls,
        onShowFocusHighlight: (focused) => setState(() => _focused = focused),
        child: Container(
          constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * _share),
          decoration: BoxDecoration(
            border: Border.all(color: palette.border),
            borderRadius: BorderRadius.circular(Space.radiusSm),
          ),
          foregroundDecoration: _focused
              ? BoxDecoration(
                  border: Border.all(color: palette.focus, width: 2),
                  borderRadius: BorderRadius.circular(Space.radiusSm),
                )
              : null,
          child: NotificationListener<ScrollMetricsNotification>(
            onNotification: _measured,
            // A computer's bar shows at rest too, as names below the edge may be about to go.
            child: ScrollbarTheme(
              data: ScrollbarTheme.of(context)
                  .copyWith(thumbVisibility: const WidgetStatePropertyAll(true)),
              child: ListView.builder(
                controller: _scroll,
                shrinkWrap: true,
                padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.sm),
                itemCount: list.length,
                itemBuilder: (context, at) => _HeldRow(
                  name:
                      widget.workspace.sidebar.titleOf(list[at].path) ?? fileNameOf(list[at].path),
                  older: marksOlder && list[at].older,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _HeldRow extends StatelessWidget {
  const _HeldRow({required this.name, required this.older});

  final String name;
  final bool older;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.xxs),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            name,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(fontSize: Font.uiFor(context), height: 1.4, color: palette.text),
          ),
          if (older)
            Text(
              'Older version on the server',
              style: TextStyle(fontSize: Font.small, height: 1.35, color: palette.muted),
            ),
        ],
      ),
    );
  }
}
