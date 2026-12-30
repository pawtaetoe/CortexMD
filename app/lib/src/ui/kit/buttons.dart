// Labelled buttons over Pressable: a primary one in the accent, a destructive one in red, and
// a quiet one outlined, with no fill. While `busy`, a button is off, spins beside its words
// and says it is working. LabelButton's text centres vertically in its minimum height.
import 'package:flutter/material.dart';

import '../layout.dart';
import 'app_icons.dart';
import 'app_progress.dart';
import 'motion.dart';
import 'pressable.dart';
import 'tokens.dart';

enum ButtonTone { primary, destructive, quiet }

class LabelButton extends StatelessWidget {
  const LabelButton(
    this.label, {
    super.key,
    required this.onPressed,
    this.tone = ButtonTone.quiet,
    this.busy = false,
    this.focusNode,
    this.expanded,
    this.spoken,
    this.doneLabel,
    this.done = false,
  });

  final String label;
  // Shown in the label's place while `done`; the button keeps the width of the longer one.
  final String? doneLabel;
  final bool done;
  // What screen readers say in place of the label, such as "Role: Write".
  final String? spoken;
  final VoidCallback? onPressed;
  final ButtonTone tone;
  final bool busy;
  final FocusNode? focusNode;
  // Set on a button that opens a menu: it ends in a chevron and says whether the menu is open.
  final bool? expanded;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final enabled = onPressed != null && !busy;
    // Off, every tone is faint with no fill; a disabled Pressable takes no hover.
    final (Color? fill, Color hover, Color text, Color edge) = switch (tone) {
      _ when !enabled => (null, palette.hover, palette.faint, palette.faint),
      ButtonTone.primary => (
        palette.accentFill,
        palette.accentHover,
        palette.onAccent,
        palette.accentFill,
      ),
      ButtonTone.destructive => (
        palette.errorFill,
        palette.errorHover,
        palette.onAccent,
        palette.errorFill,
      ),
      ButtonTone.quiet => (null, palette.hover, palette.text, palette.outline),
    };
    Widget said(String words) => Text(
      words,
      textAlign: TextAlign.center,
      style: TextStyle(fontSize: Font.uiFor(context), fontWeight: FontWeight.w500, color: text),
    );
    final name = doneLabel == null
        ? said(label)
        : IndexedStack(
            index: done ? 1 : 0,
            alignment: Alignment.center,
            children: [said(label), said(doneLabel!)],
          );
    final words = expanded == null
        ? name
        : Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Flexible(child: name),
              const SizedBox(width: Space.xs),
              Icon(AppIcons.dropdown, size: 16, color: text),
            ],
          );
    final button = Pressable(
      onPressed: enabled ? onPressed : null,
      focusNode: focusNode,
      label: busy ? '${spoken ?? label}, working' : spoken,
      fill: fill,
      hoverFill: hover,
      padding: EdgeInsets.zero,
      child: Container(
        // A finger's height on a phone.
        constraints: BoxConstraints(minHeight: isPhone(context) ? touchTarget : 32),
        padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.tight),
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(Space.radius),
          border: Border.all(color: edge),
        ),
        child: Center(
          widthFactor: 1,
          heightFactor: 1,
          // Busy, a spinner joins the words, which stay; the button widens to make room.
          child: ExcludeSemantics(
            excluding: busy || spoken != null,
            child: AnimatedSize(
              duration: Motion.colourFor(context),
              curve: Motion.curve,
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (busy) ...[
                    AppProgress.spinner(size: 14, color: text),
                    const SizedBox(width: Space.sm),
                  ],
                  Flexible(child: words),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    return expanded == null ? button : Semantics(expanded: expanded, child: button);
  }
}
