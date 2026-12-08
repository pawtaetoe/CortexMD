// One sidebar row: a caret for a page with sub-pages, its icon and title. Only its mark
// listens to the open page, so a page switch rebuilds the two rows whose mark moved.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../state/sidebar_state.dart';
import '../motion.dart';
import '../pressable.dart';
import '../selector.dart';
import '../tokens.dart';

const _indent = 14.0;
const _caretWidth = 20.0;

class TreeRowTile extends StatelessWidget {
  const TreeRowTile({
    super.key,
    required this.shown,
    required this.currentPath,
    required this.onOpen,
    required this.onToggle,
  });

  final VisibleRow shown;
  final ValueListenable<String?> currentPath;
  final void Function(String path, String title) onOpen;
  final void Function(String key) onToggle;

  @override
  Widget build(BuildContext context) {
    final row = shown.row;
    final path = row.path;
    final hasChildren = row.descendants > 0 && shown.parentTitle == null;
    return Padding(
      padding: EdgeInsets.only(left: shown.depth * _indent),
      child: Row(
        children: [
          SizedBox(
            width: _caretWidth,
            child: hasChildren
                ? _Caret(expanded: shown.expanded, title: row.title, onTap: () => onToggle(row.key))
                : null,
          ),
          Expanded(
            child: ValueSelector<String?, bool>(
              listenable: currentPath,
              select: (current) => path != null && current == path,
              builder: (context, open, _) => RowBody(
                shown: shown,
                open: open,
                onPressed: path == null ? () => onToggle(row.key) : () => onOpen(path, row.title),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

// The row's pressable part; public so render-scope tests can count its rebuilds.
class RowBody extends StatelessWidget {
  const RowBody({super.key, required this.shown, required this.open, required this.onPressed});

  final VisibleRow shown;
  final bool open;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final row = shown.row;
    final folder = row.path == null;
    final parent = shown.parentTitle;
    return Pressable(
      onPressed: onPressed,
      selected: open,
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 4),
      child: Row(
        children: [
          if (row.icon != null) ...[
            Text(row.icon!, style: const TextStyle(fontSize: 13)),
            const SizedBox(width: 6),
          ],
          Flexible(
            child: Text(
              row.title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: Font.ui,
                color: folder ? palette.muted : palette.text,
                fontWeight: open ? FontWeight.w500 : FontWeight.w400,
              ),
            ),
          ),
          if (parent != null) ...[
            const SizedBox(width: 6),
            Flexible(
              child: Text(
                parent,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.small, color: palette.muted),
              ),
            ),
          ],
        ],
      ),
    );
  }
}

// Folding is instant; only the caret turns (docs/03 §4).
class _Caret extends StatelessWidget {
  const _Caret({required this.expanded, required this.title, required this.onTap});

  final bool expanded;
  final String title;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Pressable(
      onPressed: onTap,
      label: expanded ? 'Fold $title' : 'Unfold $title',
      padding: const EdgeInsets.all(1),
      child: AnimatedRotation(
        turns: expanded ? 0.25 : 0,
        duration: Motion.reduced(context) ? Duration.zero : Motion.colour,
        curve: Motion.curve,
        child: Icon(Icons.chevron_right, size: 14, color: palette.faint),
      ),
    );
  }
}
