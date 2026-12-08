// The sidebar (docs/03 §4 item 0): New page, the title search, the page trees (Server above
// Local while a server is open), and Bin and Settings at the foot.
import 'package:flutter/material.dart';

import '../../rust/api/tree.dart';
import '../../state/sidebar_state.dart';
import '../../state/workspace.dart';
import '../pressable.dart';
import '../tokens.dart';
import 'tree_row.dart';

const _rowExtent = 32.0;

class Sidebar extends StatefulWidget {
  const Sidebar({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<Sidebar> createState() => _SidebarState();
}

class _SidebarState extends State<Sidebar> {
  // What New page last couldn't do, shown under the search box until the next try.
  final _notice = ValueNotifier<String?>(null);

  Workspace get _workspace => widget.workspace;

  Future<void> _newPage(SideKind side) async {
    _notice.value = null;
    _notice.value = await _workspace.newPage(side);
  }

  @override
  void dispose() {
    _notice.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final sidebar = _workspace.sidebar;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: 'Sidebar',
      child: ColoredBox(
        color: palette.sidebar,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(Space.md, Space.lg, Space.md, Space.md),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _Header(
                onNewPage: () {
                  final sides = sidebar.sides.value;
                  _newPage(sides.isEmpty ? SideKind.local : sides.first);
                },
              ),
              const SizedBox(height: Space.md),
              _SearchField(onChanged: sidebar.search),
              ValueListenableBuilder<String?>(
                valueListenable: _notice,
                builder: (context, notice, _) => notice == null
                    ? const SizedBox.shrink()
                    : Padding(
                        padding: const EdgeInsets.fromLTRB(Space.sm, Space.sm, Space.sm, 0),
                        child: Text(
                          notice,
                          style: TextStyle(fontSize: Font.small, color: palette.error),
                        ),
                      ),
              ),
              const SizedBox(height: Space.md),
              Expanded(
                child: _Trees(workspace: _workspace, onNewPage: _newPage),
              ),
              Divider(height: Space.lg, thickness: 1, color: palette.border),
              _FootButton(icon: Icons.delete_outline, label: 'Bin', onPressed: _workspace.openBin),
              _FootButton(
                icon: Icons.settings_outlined,
                label: 'Settings',
                onPressed: _workspace.openSettings,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Header extends StatelessWidget {
  const _Header({required this.onNewPage});

  final VoidCallback onNewPage;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Row(
      children: [
        Padding(
          padding: const EdgeInsets.only(left: Space.sm),
          child: Text(
            'CortexMD',
            style: TextStyle(
              fontSize: Font.ui,
              fontWeight: FontWeight.w600,
              letterSpacing: -0.2,
              color: palette.text,
            ),
          ),
        ),
        const Spacer(),
        Pressable(
          onPressed: onNewPage,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(Icons.add, size: 16, color: palette.muted),
              const SizedBox(width: 4),
              Text(
                'New page',
                style: TextStyle(fontSize: Font.ui, color: palette.text),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class _SearchField extends StatelessWidget {
  const _SearchField({required this.onChanged});

  final ValueChanged<String> onChanged;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    OutlineInputBorder border(Color colour) => OutlineInputBorder(
      borderRadius: BorderRadius.circular(Space.radius),
      borderSide: BorderSide(color: colour),
    );
    return TextField(
      onChanged: onChanged,
      style: TextStyle(fontSize: Font.ui, color: palette.text),
      decoration: InputDecoration(
        isDense: true,
        hintText: 'Search pages',
        hintStyle: TextStyle(color: palette.faint),
        prefixIcon: Icon(Icons.search, size: 16, color: palette.faint),
        prefixIconConstraints: const BoxConstraints(minWidth: 32),
        filled: true,
        fillColor: palette.raised,
        contentPadding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: 8),
        enabledBorder: border(palette.border),
        focusedBorder: border(palette.focus),
      ),
    );
  }
}

// The sides' sections in one lazy scrolling list.
class _Trees extends StatelessWidget {
  const _Trees({required this.workspace, required this.onNewPage});

  final Workspace workspace;
  final ValueChanged<SideKind> onNewPage;

  @override
  Widget build(BuildContext context) {
    final sidebar = workspace.sidebar;
    return ValueListenableBuilder<TreesStatus>(
      valueListenable: sidebar.status,
      builder: (context, status, _) => switch (status) {
        TreesStatus.loading => const _TreeSkeleton(),
        TreesStatus.failed => _TreeFailed(words: sidebar.failure, onRetry: workspace.refreshTrees),
        TreesStatus.ready => ValueListenableBuilder<List<SideKind>>(
          valueListenable: sidebar.sides,
          builder: (context, sides, _) => CustomScrollView(
            slivers: [
              for (final side in sides) ...[
                if (sides.length > 1)
                  SliverToBoxAdapter(
                    child: _SideHeading(side: side, onNewPage: () => onNewPage(side)),
                  ),
                SideSection(workspace: workspace, side: side, onNewPage: () => onNewPage(side)),
              ],
            ],
          ),
        ),
      },
    );
  }
}

String sideName(SideKind side) => switch (side) {
  SideKind.server => 'Server',
  SideKind.local => 'Local',
};

class _SideHeading extends StatelessWidget {
  const _SideHeading({required this.side, required this.onNewPage});

  final SideKind side;
  final VoidCallback onNewPage;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final name = sideName(side);
    return Padding(
      padding: const EdgeInsets.only(top: Space.sm, bottom: Space.xs),
      child: Row(
        children: [
          Padding(
            padding: const EdgeInsets.only(left: Space.sm),
            child: Semantics(
              header: true,
              child: Text(
                name,
                style: TextStyle(
                  fontSize: Font.small,
                  fontWeight: FontWeight.w500,
                  color: palette.muted,
                ),
              ),
            ),
          ),
          const Spacer(),
          Pressable(
            onPressed: onNewPage,
            label: 'New page in $name',
            padding: const EdgeInsets.all(2),
            child: Icon(Icons.add, size: 14, color: palette.muted),
          ),
        ],
      ),
    );
  }
}

// One side's rows; rebuilds when its own rows change, never for the other side.
class SideSection extends StatelessWidget {
  const SideSection({
    super.key,
    required this.workspace,
    required this.side,
    required this.onNewPage,
  });

  final Workspace workspace;
  final SideKind side;
  final VoidCallback onNewPage;

  @override
  Widget build(BuildContext context) {
    final sidebar = workspace.sidebar;
    return ValueListenableBuilder<List<VisibleRow>>(
      valueListenable: sidebar.rowsOf(side),
      builder: (context, rows, _) {
        if (rows.isEmpty) {
          return SliverToBoxAdapter(
            child: _NoRows(searching: sidebar.filter.value.trim().isNotEmpty, onNewPage: onNewPage),
          );
        }
        return SliverFixedExtentList(
          itemExtent: _rowExtent,
          delegate: SliverChildBuilderDelegate(
            (context, index) {
              final shown = rows[index];
              return TreeRowTile(
                key: ValueKey(shown.row.key),
                shown: shown,
                currentPath: workspace.tabs.currentPath,
                onOpen: workspace.openPage,
                onToggle: sidebar.toggle,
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
  const _NoRows({required this.searching, required this.onNewPage});

  final bool searching;
  final VoidCallback onNewPage;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final words = TextStyle(fontSize: Font.ui, color: palette.muted);
    if (searching) {
      return Padding(
        padding: const EdgeInsets.all(Space.sm),
        child: Text('No page titles match.', style: words),
      );
    }
    return Padding(
      padding: const EdgeInsets.all(Space.sm),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('No pages yet.', style: words),
          const SizedBox(height: Space.xs),
          Pressable(
            onPressed: onNewPage,
            child: Text(
              'Make the first page',
              style: TextStyle(fontSize: Font.ui, color: palette.link),
            ),
          ),
        ],
      ),
    );
  }
}

// Static bars where rows will be, with no pulse (docs/03 §4).
class _TreeSkeleton extends StatelessWidget {
  const _TreeSkeleton();

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: 'Loading pages',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final width in const [0.7, 0.5, 0.8, 0.6, 0.45])
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 7),
              child: FractionallySizedBox(
                widthFactor: width,
                child: Container(
                  height: 14,
                  decoration: BoxDecoration(
                    color: palette.border,
                    borderRadius: BorderRadius.circular(4),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _TreeFailed extends StatelessWidget {
  const _TreeFailed({required this.words, required this.onRetry});

  final String words;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.all(Space.sm),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Couldn’t list your pages. $words',
            style: TextStyle(fontSize: Font.ui, color: palette.error),
          ),
          const SizedBox(height: Space.sm),
          Pressable(
            onPressed: onRetry,
            child: Text(
              'Try again',
              style: TextStyle(fontSize: Font.ui, color: palette.link),
            ),
          ),
        ],
      ),
    );
  }
}

class _FootButton extends StatelessWidget {
  const _FootButton({required this.icon, required this.label, required this.onPressed});

  final IconData icon;
  final String label;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Pressable(
      onPressed: onPressed,
      child: Row(
        children: [
          Icon(icon, size: 16, color: palette.muted),
          const SizedBox(width: Space.sm),
          Text(
            label,
            style: TextStyle(fontSize: Font.ui, color: palette.text),
          ),
        ],
      ),
    );
  }
}
