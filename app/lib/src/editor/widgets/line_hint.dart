// A faint line over an empty paragraph that is focused, or is an empty page's only line,
// saying how to add blocks and links. It is drawn over the line, never part of it, so it
// isn't saved, takes no room, doesn't move the caret and leaves clicks to the line.
import 'package:flutter/material.dart';

import '../../ui/kit/tokens.dart';
import '../../ui/layout.dart';
import '../editor_controller.dart';
import '../line_handle.dart';

const _desktopHint = 'Type / for blocks, @ to link a page';
const _phoneHint = 'Tap ⊕ for blocks';

// Read out where Tab is part of the text, as it doesn't lead out of it.
const _leaveTextHint = 'Press Escape, then Tab, to leave the text.';

// Says how to leave the text on its line while that has the focus; on a touch screen, where
// there are seldom keys to press, it says nothing.
class LeaveTextHint extends StatelessWidget {
  const LeaveTextHint({super.key, required this.focus, required this.child});

  final FocusNode focus;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    if (isTouch(context)) return child;
    return ListenableBuilder(
      listenable: focus,
      builder: (context, child) =>
          Semantics(hint: focus.hasFocus ? _leaveTextHint : null, child: child),
      child: child,
    );
  }
}

class LineHint extends StatelessWidget {
  const LineHint({
    super.key,
    required this.editor,
    required this.handle,
    required this.style,
    required this.phone,
    required this.child,
  });

  final EditorController editor;
  final LineHandle handle;
  // The line's own text style, so the hint sits where the first typed letter would.
  final TextStyle style;
  final bool phone;
  // The line's EditableText, in its gestures.
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final controller = handle.controller!;
    final focus = handle.focusNode!;
    final words = phone ? _phoneHint : _desktopHint;
    return ListenableBuilder(
      listenable: Listenable.merge([controller, focus]),
      builder: (context, _) {
        final shown =
            editor.editable && controller.text.isEmpty && (focus.hasFocus || editor.lineCount == 1);
        return Semantics(
          hint: shown ? words : null,
          child: Stack(
            children: [
              child,
              if (shown)
                Positioned.fill(
                  child: IgnorePointer(
                    child: ExcludeSemantics(
                      child: Text(
                        words,
                        maxLines: 1,
                        softWrap: false,
                        overflow: TextOverflow.ellipsis,
                        style: style.copyWith(color: Palette.of(context).faint),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        );
      },
    );
  }
}
