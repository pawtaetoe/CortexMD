// Popups over the window (docs/03 §4, Look & Motion): a panel in the middle (dialogs) and a
// menu under the button that opened it. Both pop open on `Motion.popSpring`, from 0.95 and
// the edge nearest what opened them, and a quick close reverses from where they show; a
// short fade alone under reduced motion. Esc or a click outside closes them, and the focus
// goes back to what opened them. On a phone a menu rises as a sheet.
// The sheet, popover and menu are parts, in popup_sheet, popup_popover and popup_menu.dart.
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'choice_strip.dart';
import '../layout.dart';
import 'motion.dart';
import 'pressable.dart';
import 'tokens.dart';

part 'popup_menu.dart';
part 'popup_popover.dart';
part 'popup_sheet.dart';

// A dialog route driven by `Motion.pop`, so it opens and closes on the spring and keeps
// its speed when a close interrupts the opening; a short fade under reduced motion.
class _PopRoute<T> extends RawDialogRoute<T> {
  _PopRoute({
    required this.reduced,
    required super.pageBuilder,
    required super.barrierLabel,
    required super.barrierColor,
    required super.transitionBuilder,
  }) : super(transitionDuration: Motion.overlay);

  final bool reduced;

  @override
  Simulation? createSimulation({required bool forward}) {
    if (reduced) return null;
    final motion = controller!;
    return Motion.pop(motion.value, forward ? 1 : 0, motion.velocity);
  }
}

Future<T?> _pop<T>(
  BuildContext context, {
  required String label,
  required Color backdrop,
  required RouteTransitionsBuilder transition,
  required WidgetBuilder builder,
}) => _returningFocus(
  () => Navigator.of(context, rootNavigator: true).push<T>(
    _PopRoute<T>(
      reduced: Motion.reduced(context),
      barrierLabel: label,
      barrierColor: backdrop,
      transitionBuilder: transition,
      pageBuilder: (context, _, _) => builder(context),
    ),
  ),
);

// Opens a popup with `open`, and once it closes gives the focus back to what had it, as
// the button that opened it. Before the caller goes on, so a focus it moves wins.
Future<T?> _returningFocus<T>(Future<T?> Function() open) async {
  final trigger = FocusManager.instance.primaryFocus;
  final result = await open();
  // Gone with its widget, or turned off since: the focus stays where the route left it.
  if (trigger != null && trigger.context != null && trigger.canRequestFocus) {
    trigger.requestFocus();
  }
  return result;
}

// A phone's sheet rises this share of its height as it fades in.
const _sheetRise = 0.04;

// A dialog panel in the middle of the window, or a full-screen sheet rising from the
// bottom on a phone; what it pops with.
Future<T?> showPanel<T>(BuildContext context, WidgetBuilder builder) => _pop<T>(
  context,
  label: 'Close',
  backdrop: Palette.of(context).backdrop,
  transition: (context, animation, _, child) => isPhone(context)
      ? _rise(context, animation, child)
      : PopIn(progress: animation, origin: Alignment.center, child: child),
  builder: builder,
);

Widget _rise(BuildContext context, Animation<double> animation, Widget child) {
  final faded = FadeTransition(opacity: animation, child: child);
  if (Motion.reduced(context)) return faded;
  return SlideTransition(
    position: Tween(begin: const Offset(0, _sheetRise), end: Offset.zero).animate(animation),
    child: faded,
  );
}

// The raised card a panel sits in, named for screen readers; on a phone it fills the
// screen inside the safe area, above the keyboard. On a computer, what doesn't fit the
// window scrolls.
class PanelCard extends StatelessWidget {
  const PanelCard({
    super.key,
    required this.label,
    required this.child,
    this.width = 420,
    this.scrolls = true,
  });

  final String label;
  final Widget child;
  final double width;
  // Off for a child that scrolls its own list in the height it is given.
  final bool scrolls;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    if (isPhone(context)) {
      return Semantics(
        scopesRoute: true,
        namesRoute: true,
        explicitChildNodes: true,
        label: label,
        child: ColoredBox(
          color: palette.raised,
          child: SafeArea(
            maintainBottomViewPadding: true,
            child: Padding(
              padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
              child: Align(
                alignment: Alignment.topCenter,
                child: Material(type: MaterialType.transparency, child: child),
              ),
            ),
          ),
        ),
      );
    }
    return Center(
      child: Semantics(
        scopesRoute: true,
        namesRoute: true,
        explicitChildNodes: true,
        label: label,
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxWidth: width,
            maxHeight: MediaQuery.sizeOf(context).height - 2 * Space.xxl,
          ),
          child: Container(
            decoration: BoxDecoration(
              color: palette.raised,
              borderRadius: BorderRadius.circular(Space.radius + 4),
              border: Border.all(color: palette.border),
              boxShadow: Elevation.overlay(palette),
            ),
            child: Material(
              type: MaterialType.transparency,
              child: scrolls ? SingleChildScrollView(child: child) : child,
            ),
          ),
        ),
      ),
    );
  }
}

// A panel's heading with its close button; `editable` takes the title's place when it can be
// changed there.
class PanelHeading extends StatelessWidget {
  const PanelHeading(this.title, {super.key, required this.onClose, this.editable});

  final String title;
  final VoidCallback onClose;
  final Widget? editable;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final phone = isPhone(context);
    return Row(
      children: [
        Expanded(
          child:
              editable ??
              Semantics(
                header: true,
                child: Text(
                  title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: Font.heading,
                    fontWeight: FontWeight.w600,
                    color: palette.text,
                  ),
                ),
              ),
        ),
        Pressable(
          onPressed: onClose,
          label: 'Close',
          padding: EdgeInsets.all(phone ? Space.snug : Space.xs),
          child: Icon(Icons.close, size: phone ? 24 : 16, color: palette.muted),
        ),
      ],
    );
  }
}
