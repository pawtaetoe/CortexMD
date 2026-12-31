// The formatting toolbar over selected text: bold, italic, underline, strike, code, link and math,
// each lit when all the selection has it. It follows the selection and the scroll on its
// own, so showing or moving it rebuilds nothing else. Clicks never take the focus.
import 'package:flutter/material.dart';

import '../../ui/keys.dart';
import '../../ui/kit/app_icons.dart';
import '../../ui/layout.dart';
import '../../ui/kit/pressable.dart';
import '../../ui/kit/tokens.dart';
import '../editor_controller.dart';
import '../inline_menu.dart';
import '../model/inline.dart';
import '../model/selection.dart';
import 'editor_overlay.dart';
import 'floating_menu.dart';

class FormatToolbar extends StatelessWidget {
  const FormatToolbar({super.key, required this.editor, required this.moves});

  final EditorController editor;
  // Told as the page's lines move.
  final Listenable moves;

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<DocSelection?>(
      valueListenable: editor.selectionNotifier,
      builder: (context, selection, _) => ListenableBuilder(
        listenable: Listenable.merge([moves, editor.revision, editor.panel, editor.inlineMenu]),
        builder: (context, _) {
          if (editor.panel.value != null || editor.inlineMenu.value != null) {
            return const SizedBox.shrink();
          }
          final comments = editor.review?.rights.startsThreads ?? false;
          if (!editor.editable && !comments) return const SizedBox.shrink();
          // A phone's keyboard bar has the marks; the toolbar stays for commenting alone.
          if (editor.editable && isPhone(context)) return const SizedBox.shrink();
          final rect = selection == null || selection.isCollapsed ? null : editor.selectionRect();
          if (rect == null) return const SizedBox.shrink();
          return Anchored(
            anchor: localRect(context, rect),
            above: true,
            child: ToolbarCard(editor: editor, anchor: rect),
          );
        },
      ),
    );
  }
}

// The toolbar's buttons; public so render-scope tests can count its builds.
class ToolbarCard extends StatelessWidget {
  const ToolbarCard({super.key, required this.editor, required this.anchor});

  final EditorController editor;
  final Rect anchor;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final review = editor.review;
    Widget button(String label, IconData icon, String? mark, VoidCallback onPressed) {
      final on = mark != null && editor.selectionHasMark(mark);
      return Tooltip(
        message: label,
        // The selection keeps the focus, so a button never takes it.
        child: ExcludeFocus(
          child: Semantics(
            toggled: mark == null ? null : on,
            child: Pressable(
              onPressed: onPressed,
              label: label,
              fill: on ? palette.selected : null,
              hoverFill: on ? palette.selected : null,
              // A finger's size on a phone, where the toolbar shows for commenting.
              padding: const EdgeInsets.all(Space.tight),
              child: ExcludeSemantics(
                child: Icon(icon, size: 17, color: on ? palette.accent : palette.text),
              ),
            ),
          ),
        ),
      );
    }

    final turnable = editor.editable ? editor.selectedTextLine() : null;
    return Semantics(
      container: true,
      label: 'Formatting',
      child: MenuCard(
        width: null,
        // On to a second line where one is too long, so every button can be pressed.
        child: Wrap(
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            if (turnable != null)
              // Together, so the line between never ends up alone.
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  _TurnIntoButton(editor: editor, lineId: turnable),
                  Container(
                    width: 1,
                    height: 20,
                    margin: const EdgeInsets.symmetric(horizontal: Space.xxs),
                    color: palette.border,
                  ),
                ],
              ),
            if (editor.editable) ...[
              button(
                'Bold (${keyLabel('B')})',
                AppIcons.bold,
                'bold',
                () => editor.toggleMark(Mark.bold),
              ),
              button(
                'Italic (${keyLabel('I')})',
                AppIcons.italic,
                'italic',
                () => editor.toggleMark(Mark.italic),
              ),
              button(
                'Underline (${keyLabel('U')})',
                AppIcons.underline,
                'underline',
                () => editor.toggleMark(Mark.underline),
              ),
              button(
                'Strikethrough (${keyLabel('S', shift: true)})',
                AppIcons.strikethrough,
                'strike',
                () => editor.toggleMark(Mark.strike),
              ),
              button(
                'Inline code (${keyLabel('E')})',
                AppIcons.inlineCode,
                'code',
                () => editor.toggleMark(Mark.code),
              ),
              button(
                'Link (${keyLabel('K')})',
                AppIcons.link,
                'link',
                () => editor.openPanel(LinkPanel(anchor)),
              ),
              button(
                'Math (${keyLabel('M', shift: true)})',
                AppIcons.math,
                null,
                editor.selectionToMath,
              ),
            ],
            if (review != null && review.rights.startsThreads)
              button(
                'Comment',
                AppIcons.addComment,
                null,
                () => review.draft(editor.selectedPassage()),
              ),
          ],
        ),
      ),
    );
  }
}

// "Turn into ▾": the block types the selection's first line can become, in a menu below it.
class _TurnIntoButton extends StatelessWidget {
  const _TurnIntoButton({required this.editor, required this.lineId});

  final EditorController editor;
  final int lineId;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ExcludeFocus(
      child: Pressable(
        label: 'Turn into',
        onPressed: () {
          final box = context.findRenderObject()! as RenderBox;
          editor.openPanel(TurnIntoPanel(box.localToGlobal(Offset.zero) & box.size, lineId));
        },
        padding: const EdgeInsets.fromLTRB(Space.sm, 5, Space.xs, 5),
        child: ExcludeSemantics(
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                'Turn into',
                style: TextStyle(fontSize: Font.ui, color: palette.text),
              ),
              Icon(AppIcons.dropdown, size: 16, color: palette.muted),
            ],
          ),
        ),
      ),
    );
  }
}
