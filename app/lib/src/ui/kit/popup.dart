// Popups over the window (docs/03 §4, Look & Motion): a panel in the middle (dialogs) and a
// menu under the button that opened it. Both pop open on `Motion.popSpring`, from 0.95 and
// the edge nearest what opened them, and a quick close reverses from where they show; a
// short fade alone under reduced motion. Esc or a click outside closes them, asking first if
// that loses typed words, and the focus goes back to what opened them. On a phone a menu rises
// as a sheet.
// The sheet, popover, menu and that question are parts, in popup_sheet, popup_popover,
// popup_menu and popup_guard.dart.
import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'app_icons.dart';
import 'buttons.dart';
import 'choice_strip.dart';
import 'key_cap.dart';
import 'kit_icon.dart';
import '../confirm.dart';
import '../layout.dart';
import 'motion.dart';
import 'notice_room.dart';
import 'pressable.dart';
import 'tokens.dart';

part 'popup_guard.dart';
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
      pageBuilder: (context, _, _) => _TypedGuard(child: Builder(builder: builder)),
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

// `child` as a route of its own that screen readers announce by `label`.
Widget _namedRoute(String label, Widget child) => Semantics(
  scopesRoute: true,
  namesRoute: true,
  explicitChildNodes: true,
  label: label,
  child: child,
);

// The widget at `context`, in the overlay's coordinates.
Rect _anchorOf(BuildContext context) {
  final overlay = Overlay.of(context).context.findRenderObject()! as RenderBox;
  final box = context.findRenderObject()! as RenderBox;
  return box.localToGlobal(Offset.zero, ancestor: overlay) & box.size;
}

// The gap between a popup and what opened it.
const _popGap = 4.0;

// Where a popup of `width` sits against `anchor`: under it, or over it near the window's
// bottom; `left` is where its left edge would like to be, kept inside the window.
class _Placement {
  _Placement._(this.left, this.below, this.room, this.width, this.anchor, this.window);

  factory _Placement(
    BuildContext context, {
    required Rect anchor,
    required double width,
    required double left,
  }) {
    final window = MediaQuery.sizeOf(context);
    final padding = MediaQuery.paddingOf(context);
    final below = anchor.bottom + _popGap < window.height * 0.6;
    return _Placement._(
      left.clamp(Space.sm, math.max<double>(Space.sm, window.width - width - Space.sm)),
      below,
      // The gap to the window's edge on its side, less the gap to the anchor and a margin.
      (below ? window.height - anchor.bottom - padding.bottom : anchor.top - padding.top) -
          _popGap -
          Space.sm,
      width,
      anchor,
      window,
    );
  }

  final double left;
  final bool below;
  // The height the popup has before it meets the window's edge.
  final double room;
  final double width;
  final Rect anchor;
  final Size window;

  // `child` popping in from the corner at `originX` (-1 left, 1 right) nearest the anchor.
  Widget place(BuildContext context, {required double originX, required Widget child}) => Stack(
    children: [
      Positioned(
        left: left,
        top: below ? anchor.bottom + _popGap : null,
        bottom: below ? null : window.height - anchor.top + _popGap,
        width: width,
        child: PopIn(
          progress: ModalRoute.of(context)!.animation!,
          origin: Alignment(originX, below ? -1 : 1),
          towards: below ? 1 : -1,
          child: child,
        ),
      ),
    ],
  );
}

// A phone's sheet rises this share of its height as it fades in.
const _sheetRise = 0.04;

// A dialog panel in the middle of the window, or a full-screen sheet rising from the
// bottom on a phone; what it pops with. `dims` is off over a popup that dims already.
Future<T?> showPanel<T>(BuildContext context, WidgetBuilder builder, {bool dims = true}) => _pop<T>(
  context,
  label: 'Close',
  backdrop: dims ? Palette.of(context).backdrop : Palette.clear,
  transition: (context, animation, _, child) => isPhone(context)
      ? _rise(context, animation, child)
      : PopIn(progress: animation, origin: Alignment.center, child: child),
  // A phone's panel fills the screen, its buttons at the foot; the notices stay above them.
  builder: (context) => NoticeRoom(
    height: isPhone(context) ? touchTarget + 2 * Space.lg : 0,
    child: builder(context),
  ),
);

// Whether the panel at `context` is still open once its work is done. One the user closed is
// mounted until it has faded, and a second pop would take the page under it.
bool panelOpen(BuildContext context) => ModalRoute.of(context)?.isActive ?? false;

Widget _rise(BuildContext context, Animation<double> animation, Widget child) {
  final faded = FadeTransition(opacity: animation, child: child);
  if (Motion.reduced(context)) return faded;
  return SlideTransition(
    position: Tween(begin: const Offset(0, _sheetRise), end: Offset.zero).animate(animation),
    child: faded,
  );
}

// The raised card a panel sits in, named for screen readers; on a phone it fills the
// screen inside the safe area, above the keyboard. What doesn't fit scrolls.
class PanelCard extends StatefulWidget {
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
  State<PanelCard> createState() => _PanelCardState();
}

class _PanelCardState extends State<PanelCard> {
  // Carries what is typed and the focus over when a resized window swaps the two cards.
  final _body = GlobalKey();

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final body = Material(
      key: _body,
      type: MaterialType.transparency,
      child: widget.scrolls ? SingleChildScrollView(child: widget.child) : widget.child,
    );
    if (isPhone(context)) {
      return _namedRoute(
        widget.label,
        ColoredBox(
          color: palette.raised,
          child: SafeArea(
            maintainBottomViewPadding: true,
            child: Padding(
              padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
              child: Align(alignment: Alignment.topCenter, child: body),
            ),
          ),
        ),
      );
    }
    // A tablet's keyboard takes room too.
    final keyboard = MediaQuery.viewInsetsOf(context).bottom;
    final room = MediaQuery.sizeOf(context).height - keyboard;
    return Padding(
      padding: EdgeInsets.only(bottom: keyboard),
      child: Center(
        child: _namedRoute(
          widget.label,
          ConstrainedBox(
            constraints: BoxConstraints(
              maxWidth: widget.width,
              // The margin gives way first where little is left.
              maxHeight: room - 2 * math.min(Space.xxl, room / 10),
            ),
            child: Container(
              decoration: BoxDecoration(
                color: palette.raised,
                borderRadius: BorderRadius.circular(Space.radiusLg),
                border: Border.all(color: palette.border),
                boxShadow: Elevation.overlay(palette),
              ),
              child: body,
            ),
          ),
        ),
      ),
    );
  }
}

// A panel's heading with its close button, which asks as Escape does unless `onClose` is given;
// `editable` takes the title's place when it can be changed there.
class PanelHeading extends StatelessWidget {
  const PanelHeading(this.title, {super.key, this.onClose, this.editable});

  final String title;
  final VoidCallback? onClose;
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
                  // A page's, person's or pull request's name can be long.
                  maxLines: 3,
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
          onPressed: onClose ?? () => askToClose(context),
          label: 'Close',
          padding: EdgeInsets.all(phone ? Space.snug : Space.xs),
          child: Icon(AppIcons.close, size: phone ? 24 : 16, color: palette.muted),
        ),
      ],
    );
  }
}

// A panel's heading with its close button, and a few muted words under it.
class PanelIntro extends StatelessWidget {
  const PanelIntro(this.title, {super.key, required this.words, this.onClose});

  final String title;
  final String words;
  final VoidCallback? onClose;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      PanelHeading(title, onClose: onClose),
      const SizedBox(height: Space.xs),
      Text(
        words,
        style: TextStyle(fontSize: Font.small, height: 1.5, color: Palette.of(context).muted),
      ),
    ],
  );
}

// A panel's foot: Cancel, which asks to close it, then the primary `action`; `onAction` null leaves
// the action off, and `busy` shows it working. `lockCancel` turns Cancel off while busy.
// It wraps under itself when a large text size leaves no room side by side.
class PanelFooter extends StatelessWidget {
  const PanelFooter({
    super.key,
    required String this.action,
    required this.onAction,
    this.busy = false,
    this.lockCancel = false,
  }) : primary = null;

  // For a primary button that is more than a label, as one that locks while read-only.
  const PanelFooter.custom({super.key, required Widget this.primary})
    : action = null,
      onAction = null,
      busy = false,
      lockCancel = false;

  final String? action;
  final VoidCallback? onAction;
  final bool busy;
  final bool lockCancel;
  final Widget? primary;

  @override
  Widget build(BuildContext context) => SizedBox(
    width: double.infinity,
    child: Wrap(
      alignment: WrapAlignment.end,
      crossAxisAlignment: WrapCrossAlignment.center,
      spacing: Space.sm,
      runSpacing: Space.sm,
      children: [
        LabelButton('Cancel', onPressed: lockCancel && busy ? null : () => askToClose(context)),
        primary ?? LabelButton(action!, tone: ButtonTone.primary, busy: busy, onPressed: onAction),
      ],
    ),
  );
}
