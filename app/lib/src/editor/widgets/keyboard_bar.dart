// A phone's formatting bar, riding on the keyboard while a line has the focus: insert a
// block, the block's menu, bold, italic, underline, strike, code, link, comment, undo, redo, and a
// button that puts the keyboard away. It takes the place of the toolbar over a selection and of the
// block handle a mouse would hover. Taps never take the focus from the line.
import 'package:flutter/material.dart';

import '../../ui/kit/app_icons.dart';
import '../../ui/layout.dart';
import '../../ui/kit/tokens.dart';
import '../editor_controller.dart';
import '../inline_menu.dart';
import '../model/inline.dart';

double get keyboardBarHeight => touchTarget;

class KeyboardBar extends StatelessWidget {
  const KeyboardBar({super.key, required this.editor});

  final EditorController editor;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: Listenable.merge([FocusManager.instance, editor.selectionNotifier, editor.panel]),
      builder: (context, _) {
        final shown = editor.editable && editor.panel.value == null && editor.lineFocused;
        return shown ? KeyboardBarRow(editor: editor) : const SizedBox.shrink();
      },
    );
  }
}

// The bar's buttons; public so render-scope tests can count its builds.
class KeyboardBarRow extends StatelessWidget {
  const KeyboardBarRow({super.key, required this.editor});

  final EditorController editor;

  void _blockMenu() {
    final at = editor.selection?.extent;
    final caret = editor.caretRect();
    if (at != null && caret != null) editor.openPanel(BlockMenuPanel(caret, at.line));
  }

  void _link() {
    final rect = editor.selectionRect();
    if (rect != null) editor.openPanel(LinkPanel(rect));
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final selected = !(editor.selection?.isCollapsed ?? true);
    final review = editor.review;
    return Semantics(
      container: true,
      label: 'Formatting',
      child: Container(
        height: keyboardBarHeight,
        decoration: BoxDecoration(
          color: palette.raised,
          border: Border(top: BorderSide(color: palette.border)),
        ),
        child: Row(
          children: [
            Expanded(
              child: ListView(
                scrollDirection: Axis.horizontal,
                padding: const EdgeInsets.symmetric(horizontal: Space.xs),
                children: [
                  _BarButton('Insert block', AppIcons.add, onPressed: editor.openSlashMenu),
                  _BarButton('Block menu', AppIcons.dragHandle, onPressed: _blockMenu),
                  _BarButton(
                    'Bold',
                    AppIcons.bold,
                    on: editor.selectionHasMark('bold'),
                    onPressed: () => editor.toggleMark(Mark.bold),
                  ),
                  _BarButton(
                    'Italic',
                    AppIcons.italic,
                    on: editor.selectionHasMark('italic'),
                    onPressed: () => editor.toggleMark(Mark.italic),
                  ),
                  _BarButton(
                    'Underline',
                    AppIcons.underline,
                    on: editor.selectionHasMark('underline'),
                    onPressed: () => editor.toggleMark(Mark.underline),
                  ),
                  _BarButton(
                    'Strikethrough',
                    AppIcons.strikethrough,
                    on: editor.selectionHasMark('strike'),
                    onPressed: () => editor.toggleMark(Mark.strike),
                  ),
                  _BarButton(
                    'Inline code',
                    AppIcons.inlineCode,
                    on: editor.selectionHasMark('code'),
                    onPressed: () => editor.toggleMark(Mark.code),
                  ),
                  _BarButton(
                    'Link',
                    AppIcons.link,
                    on: editor.selectionHasMark('link'),
                    onPressed: selected ? _link : null,
                  ),
                  if (review != null && review.rights.startsThreads)
                    _BarButton(
                      'Comment',
                      AppIcons.addComment,
                      onPressed: selected ? () => review.draft(editor.selectedPassage()) : null,
                    ),
                  _BarButton('Undo', AppIcons.undo, onPressed: editor.undo),
                  _BarButton('Redo', AppIcons.redo, onPressed: editor.redo),
                ],
              ),
            ),
            VerticalDivider(width: 1, thickness: 1, color: palette.border),
            _BarButton(
              'Hide keyboard',
              AppIcons.hideKeyboard,
              onPressed: () => FocusManager.instance.primaryFocus?.unfocus(),
            ),
          ],
        ),
      ),
    );
  }
}

class _BarButton extends StatelessWidget {
  const _BarButton(this.label, this.icon, {required this.onPressed, this.on = false});

  final String label;
  final IconData icon;
  // Null greys the button out, as Link with nothing selected.
  final VoidCallback? onPressed;
  final bool on;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final colour = onPressed == null
        ? palette.faint
        : on
        ? palette.accent
        : palette.text;
    // Held down, a button names itself: a finger covers the icon, and a tap does the action.
    return Tooltip(
      message: label,
      triggerMode: TooltipTriggerMode.longPress,
      excludeFromSemantics: true,
      child: Semantics(
        button: true,
        enabled: onPressed != null,
        toggled: on ? true : null,
        label: label,
        excludeSemantics: true,
        child: InkResponse(
          canRequestFocus: false,
          onTap: onPressed,
          radius: touchTarget / 2,
          child: Container(
            width: touchTarget,
            height: touchTarget,
            alignment: Alignment.center,
            child: Container(
              padding: const EdgeInsets.all(Space.xs),
              decoration: BoxDecoration(
                color: on ? palette.selected : null,
                borderRadius: BorderRadius.circular(Space.radius),
              ),
              child: Icon(icon, size: 22, color: colour),
            ),
          ),
        ),
      ),
    );
  }
}
