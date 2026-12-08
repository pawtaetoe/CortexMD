// A quiet button: a soft fill on hover and press that eases in over 120 ms, an instant
// focus ring, Enter and Space from the keyboard, and a button for screen readers.
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'motion.dart';
import 'tokens.dart';

class Pressable extends StatefulWidget {
  const Pressable({
    super.key,
    required this.onPressed,
    required this.child,
    this.label,
    this.selected = false,
    this.fill,
    this.hoverFill,
    this.padding = const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 6),
    this.radius = Space.radiusSm,
    this.focusNode,
    this.onMiddleClick,
  });

  final VoidCallback? onPressed;
  final Widget child;
  // What screen readers say when the child shows no text.
  final String? label;
  final bool selected;
  // The resting fill; none by default.
  final Color? fill;
  // The fill under the pointer; the soft hover fill by default.
  final Color? hoverFill;
  final EdgeInsets padding;
  final double radius;
  final FocusNode? focusNode;
  final VoidCallback? onMiddleClick;

  @override
  State<Pressable> createState() => _PressableState();
}

class _PressableState extends State<Pressable> {
  var _hovered = false;
  var _focused = false;

  late final _actions = <Type, Action<Intent>>{
    ActivateIntent: CallbackAction<ActivateIntent>(onInvoke: (_) => widget.onPressed?.call()),
  };

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final fill = widget.selected
        ? palette.selected
        : _hovered && widget.onPressed != null
        ? widget.hoverFill ?? palette.hover
        : widget.fill ?? palette.hover.withAlpha(0);
    return Semantics(
      button: true,
      selected: widget.selected,
      label: widget.label,
      child: FocusableActionDetector(
        focusNode: widget.focusNode,
        enabled: widget.onPressed != null,
        actions: _actions,
        shortcuts: const {
          SingleActivator(LogicalKeyboardKey.enter): ActivateIntent(),
          SingleActivator(LogicalKeyboardKey.space): ActivateIntent(),
        },
        mouseCursor: widget.onPressed == null ? MouseCursor.defer : SystemMouseCursors.click,
        onShowHoverHighlight: (hovered) => setState(() => _hovered = hovered),
        onShowFocusHighlight: (focused) => setState(() => _focused = focused),
        child: Listener(
          onPointerDown: (event) {
            if (event.buttons == kMiddleMouseButton) widget.onMiddleClick?.call();
          },
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: widget.onPressed,
            // The ring shows at once; only the fill eases.
            child: DecoratedBox(
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(widget.radius + 2),
                border: Border.all(
                  color: _focused ? palette.focus : palette.focus.withAlpha(0),
                  width: 2,
                ),
              ),
              child: AnimatedContainer(
                duration: Motion.colour,
                curve: Motion.curve,
                padding: widget.padding,
                decoration: BoxDecoration(
                  color: fill,
                  borderRadius: BorderRadius.circular(widget.radius),
                ),
                child: widget.child,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
