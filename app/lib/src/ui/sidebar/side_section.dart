part of 'sidebar.dart';

// One section's rows; rebuilds when its own rows change, never for another section.
class SideSection extends StatefulWidget {
  const SideSection({
    super.key,
    required this.workspace,
    required this.section,
    required this.onOpen,
    this.touch = false,
  });

  final Workspace workspace;
  final Section section;
  final PageOpener onOpen;
  final bool touch;

  @override
  State<SideSection> createState() => _SideSectionState();
}

class _SideSectionState extends State<SideSection> {
  final _list = GlobalKey();
  // Every row's height as last built, which the scroll to the open row counts in.
  var _extent = 0.0;

  @override
  void initState() {
    super.initState();
    widget.workspace.tabs.currentPath.addListener(_showOpenRow);
    _showOpenRow();
  }

  @override
  void dispose() {
    widget.workspace.tabs.currentPath.removeListener(_showOpenRow);
    super.dispose();
  }

  // Once the tree has unfolded to the open page, scrolls the least that shows its row; focus
  // stays where it is.
  void _showOpenRow() {
    if (widget.workspace.tabs.currentPath.value == null) return;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) => _scrollToOpenRow())
      ..ensureVisualUpdate();
  }

  void _scrollToOpenRow() {
    final path = widget.workspace.tabs.currentPath.value;
    final rows = widget.workspace.sidebar.rowsOf(widget.section.id).value;
    final index = rows.indexWhere((shown) => shown.row.path == path);
    final position = mounted ? Scrollable.maybeOf(context)?.position : null;
    if (_list.currentContext?.findRenderObject() case final RenderSliver sliver
        when index >= 0 && position != null) {
      _scrollTo(position, sliver.constraints.precedingScrollExtent, index);
    }
  }

  void _scrollTo(ScrollPosition position, double listTop, int index) {
    final top = listTop + index * _extent;
    final bottom = top + _extent - position.viewportDimension;
    final target = top < position.pixels ? top : (bottom > position.pixels ? bottom : null);
    if (target == null) return;
    final to = target.clamp(position.minScrollExtent, position.maxScrollExtent);
    Motion.reduced(context)
        ? position.jumpTo(to)
        : position.animateTo(to, duration: Motion.reveal, curve: Motion.curve);
  }

  @override
  Widget build(BuildContext context) {
    final workspace = widget.workspace;
    final section = widget.section;
    final touch = widget.touch;
    final onOpen = widget.onOpen;
    final sidebar = workspace.sidebar;
    // Once per build of the list, not per row.
    final extent = _extent = rowExtentOf(context, touch: touch);
    return ValueListenableBuilder<List<VisibleRow>>(
      valueListenable: sidebar.rowsOf(section.id),
      builder: (context, rows, _) {
        if (rows.isEmpty) {
          if (sidebar.foldedOf(section.id).value) return const SliverToBoxAdapter();
          return SliverToBoxAdapter(
            child: _NoRows(
              onNewPage: section.writable ? () => workspace.newPage(section.id) : null,
            ),
          );
        }
        // Rows first built a while after the change (scrolled to) just show.
        final recent =
            DateTime.now().difference(sidebar.changedAt) < const Duration(milliseconds: 300);
        return SliverFixedExtentList(
          key: _list,
          itemExtent: extent,
          delegate: SliverChildBuilderDelegate(
            (context, index) {
              final shown = rows[index];
              return TreeRowTile(
                key: ValueKey(shown.row.key),
                touch: touch,
                shown: shown,
                generation: sidebar.generation,
                extent: extent,
                animate: recent,
                currentPath: workspace.tabs.currentPath,
                sharedMarks: workspace.sharedMarks,
                // Only spaces' pages have others editing them.
                editing: section.id.startsWith('space:') ? workspace.presence.editing : null,
                writable: section.writable,
                onOpen: onOpen,
                onToggle: sidebar.toggle,
                onDrop: (page, parent) => workspace.movePage(page, parent: parent),
                onMenu: (anchor, path, {at}) =>
                    showMenuFrom(anchor, pageMenu(anchor, workspace, path), at: at),
                onAddInside: workspace.newSubPage,
              );
            },
            childCount: rows.length,
            findChildIndexCallback: (key) {
              final at = rows.indexWhere((shown) => ValueKey(shown.row.key) == key);
              return at < 0 ? null : at;
            },
          ),
        );
      },
    );
  }
}

class _NoRows extends StatelessWidget {
  const _NoRows({required this.onNewPage});

  final VoidCallback? onNewPage;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final words = TextStyle(fontSize: Font.ui, color: palette.muted);
    return Padding(
      padding: const EdgeInsets.all(Space.sm),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('No pages yet.', style: words),
          if (onNewPage != null) ...[
            const SizedBox(height: Space.xs),
            Pressable(
              onPressed: onNewPage,
              child: Text(
                'Make the first page',
                style: TextStyle(fontSize: Font.ui, color: palette.link),
              ),
            ),
          ],
        ],
      ),
    );
  }
}
