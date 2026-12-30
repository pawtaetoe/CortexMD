// The handle in a row's left gutter: shown while the pointer is over the row (always on
// touch), dragged to move the block, clicked for the block menu. Rows are drop targets with a line where the
// block would land. Hover and drop marks rebuild only the two rows they move between.
import 'package:flutter/material.dart';

import '../../ui/kit/app_icons.dart';
import '../../ui/kit/held_draggable.dart';
import '../../ui/layout.dart';
import '../../ui/kit/motion.dart';
import '../../ui/kit/selector.dart';
import '../../ui/kit/tokens.dart';
import '../editor_controller.dart';
import '../inline_menu.dart';

const handleGutter = 28.0;
// The slot beside the handle where a heading's fold caret stands, on a desktop page.
const foldGutter = 20.0;

// The rows' left margin: the handle's, and on a desktop page the fold caret's too.
double leftGutter({required bool phone}) => phone ? handleGutter : handleGutter + foldGutter;

class BlockHandle extends StatelessWidget {
  const BlockHandle({super.key, required this.editor, required this.lineId});

  final EditorController editor;
  final int lineId;

  void _openMenu(BuildContext context) {
    final box = context.findRenderObject()! as RenderBox;
    editor.openPanel(BlockMenuPanel(box.localToGlobal(Offset.zero) & box.size, lineId));
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueSelector<int?, bool>(
      listenable: editor.hoveredLine,
      select: (hovered) => hovered == lineId,
      builder: (context, hovered, child) {
        // No pointer to hover with on a touch screen, so it always shows there.
        final shown = hovered || isTouch(context);
        // Out of sight, it takes no drag from the gutter.
        return IgnorePointer(
          ignoring: !shown,
          child: AnimatedOpacity(
            opacity: shown ? 1 : 0,
            duration: Motion.colourFor(context),
            child: child,
          ),
        );
      },
      child: HeldDraggable<int>(
        data: lineId,
        // A mouse drags it vertically only, so a click still opens the menu.
        affinity: Axis.vertical,
        onDragUpdate: (details) => editor.edgeScroll?.call(details.globalPosition),
        onDragEnd: (_) {
          editor.dropAt.value = null;
          editor.edgeScroll?.call(null);
        },
        feedback: Material(
          color: palette.raised,
          elevation: 4,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(Space.radius),
            side: BorderSide(color: palette.border),
          ),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.xs),
            child: Text(
              _preview(),
              style: TextStyle(fontSize: Font.ui, color: palette.text),
            ),
          ),
        ),
        child: Builder(
          builder: (context) => Tooltip(
            message: 'Drag to move, click for the block menu',
            // On touch a long press lifts the block.
            triggerMode: isTouch(context) ? TooltipTriggerMode.manual : null,
            // Its own node, so on touch, where it always shows, it doesn't fold into its line's.
            child: Semantics(
              container: true,
              button: true,
              label: 'Block menu',
              child: MouseRegion(
                cursor: SystemMouseCursors.grab,
                // A drag handle, so not a button: the keyboard opens the block menu from the
                // text with Ctrl+/, and screen readers get the tap above.
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTap: () => _openMenu(context),
                  child: SizedBox(
                    width: handleGutter,
                    // One body line at the page's text size, so the icon centres on it.
                    height: MediaQuery.textScalerOf(context).scale(Font.body) * Font.bodyHeight,
                    child: Icon(AppIcons.dragHandle, size: 18, color: palette.faint),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  String _preview() {
    final line = editor.document.byId(lineId);
    if (line == null) return '';
    final text = line.isText ? line.text : (line.node?['type'] as String? ?? 'Block');
    return text.length > 40 ? '${text.substring(0, 40)}…' : (text.isEmpty ? 'Empty line' : text);
  }
}

// A row as a drop target for dragged blocks, with the pointer's hover for its handle.
class BlockDropTarget extends StatelessWidget {
  const BlockDropTarget({
    super.key,
    required this.editor,
    required this.lineId,
    required this.child,
  });

  final EditorController editor;
  final int lineId;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return MouseRegion(
      onEnter: (_) => editor.hoveredLine.value = lineId,
      onExit: (_) {
        if (editor.hoveredLine.value == lineId) editor.hoveredLine.value = null;
      },
      child: DragTarget<int>(
        onWillAcceptWithDetails: (details) => details.data != lineId,
        onMove: (details) {
          final box = context.findRenderObject()! as RenderBox;
          final y = box.globalToLocal(details.offset).dy;
          final at = (lineId, y > box.size.height / 2);
          if (editor.dropAt.value != at) editor.dropAt.value = at;
        },
        onLeave: (_) {
          if (editor.dropAt.value?.$1 == lineId) editor.dropAt.value = null;
        },
        onAcceptWithDetails: (details) {
          final after = editor.dropAt.value?.$2 ?? true;
          editor.dropAt.value = null;
          editor.moveBlockTo(details.data, lineId, after: after);
        },
        builder: (context, _, _) => Stack(
          clipBehavior: Clip.none,
          children: [
            child,
            Positioned.fill(
              child: IgnorePointer(
                child: ValueSelector<(int, bool)?, bool?>(
                  listenable: editor.dropAt,
                  select: (at) => at?.$1 == lineId ? at!.$2 : null,
                  builder: (context, after, _) => after == null
                      ? const SizedBox.shrink()
                      : Align(
                          alignment: after ? Alignment.bottomCenter : Alignment.topCenter,
                          child: Container(
                            height: 2,
                            margin: const EdgeInsets.only(left: handleGutter),
                            color: palette.accent,
                          ),
                        ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
