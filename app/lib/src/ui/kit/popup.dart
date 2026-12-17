// Popups over the window (docs/03 §4, Look & Motion): a panel in the middle (dialogs) and a
// menu under the button that opened it. Both pop open on `Motion.popSpring`, from 0.95 and
// the edge nearest what opened them, and a quick close reverses from where they show; a
// short fade alone under reduced motion. Esc or a click outside closes them, and the focus
// goes back to what opened them. On a phone a menu rises as a sheet.
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'choice_strip.dart';
import '../layout.dart';
import 'motion.dart';
import 'pressable.dart';
import 'tokens.dart';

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

// A sheet rising from the bottom of a phone, dragged down to close. It follows the finger,
// and opens, closes and settles back on `Motion.popSpring` with the speed it is let go at;
// a drag takes it over mid-way. Material's own timing under reduced motion.
Future<T?> showSheet<T>(BuildContext context, WidgetBuilder builder) {
  final navigator = Navigator.of(context);
  final localizations = MaterialLocalizations.of(context);
  final reduced = Motion.reduced(context);
  return _returningFocus(
    () => navigator.push(
      _SheetRoute<T>(
        builder: builder,
        capturedThemes: InheritedTheme.capture(from: context, to: navigator.context),
        isScrollControlled: true,
        barrierLabel: localizations.scrimLabel,
        barrierOnTapHint: localizations.scrimOnTapHint(localizations.bottomSheetLabel),
        backgroundColor: Palette.of(context).raised,
        shape: const RoundedRectangleBorder(
          borderRadius: BorderRadius.vertical(top: Radius.circular(Space.radius + 8)),
        ),
        modalBarrierColor: Theme.of(context).bottomSheetTheme.modalBarrierColor,
        transitionAnimationController: reduced ? null : _SheetMotion(vsync: navigator),
        // Uncurved, so the sheet sits where the spring has it.
        sheetAnimationStyle: reduced
            ? null
            : const AnimationStyle(curve: Curves.linear, reverseCurve: Curves.linear),
      ),
    ),
  );
}

class _SheetRoute<T> extends ModalBottomSheetRoute<T> {
  _SheetRoute({
    required super.builder,
    super.capturedThemes,
    required super.isScrollControlled,
    super.barrierLabel,
    super.barrierOnTapHint,
    super.backgroundColor,
    super.shape,
    super.modalBarrierColor,
    super.transitionAnimationController,
    super.sheetAnimationStyle,
  });

  @override
  AnimationController createAnimationController() {
    final controller = super.createAnimationController();
    // Made for this route alone, so it goes with it.
    willDisposeAnimationController = true;
    return controller;
  }
}

// A sheet's progress, from 0 (hidden) to 1 (open), in sheet heights. Every move the sheet
// asks for, a flick included, runs on `Motion.pop` from the speed it has.
class _SheetMotion extends AnimationController {
  _SheetMotion({required super.vsync}) : super(duration: Motion.overlay);

  // Backwards to 0, so the route sees the sheet dismissed when it lands there.
  TickerFuture _to(double target, [double? speed]) {
    final spring = Motion.pop(value, target, speed ?? velocity);
    return target == 0 ? animateBackWith(spring) : animateWith(spring);
  }

  @override
  TickerFuture forward({double? from}) {
    if (from != null) value = from;
    return _to(1);
  }

  @override
  TickerFuture reverse({double? from}) {
    if (from != null) value = from;
    return _to(0);
  }

  @override
  TickerFuture fling({
    double velocity = 1.0,
    SpringDescription? springDescription,
    AnimationBehavior? animationBehavior,
  }) => _to(velocity < 0 ? 0 : 1, velocity);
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

// What a menu lists: entries that run and close it, and strips of choices that stay open.
sealed class MenuItem {
  const MenuItem();
}

// One entry of a menu: `checked` marks the current choice, `destructive` reads in red, an
// `icon` leads it, a `value` (a property's) follows it quietly, a `hint` says in a line under
// it what it does, and one not `enabled` shows greyed out.
class MenuEntry extends MenuItem {
  const MenuEntry(
    this.label,
    this.action, {
    this.checked = false,
    this.destructive = false,
    this.icon,
    this.iconColor,
    this.enabled = true,
    this.value,
    this.hint,
  });

  final String label;
  final VoidCallback action;
  final bool checked;
  final bool destructive;
  final IconData? icon;
  // The icon's colour where it isn't the muted one, as a calendar's swatch.
  final Color? iconColor;
  final bool enabled;
  final String? value;
  final String? hint;
}

// A group's name over its entries, as the page menu's Properties.
class MenuHeading extends MenuItem {
  const MenuHeading(this.label);

  final String label;
}

// A labelled row of choices, one chosen (the page menu's width and text size): choosing one
// runs `onChosen` at once and leaves the menu open, so the change shows behind it.
class MenuChoices<T> extends MenuItem {
  const MenuChoices({
    required this.label,
    required this.values,
    required this.nameOf,
    required this.spokenOf,
    required this.chosen,
    required this.onChosen,
  });

  final String label;
  final List<T> values;
  // The short name on the strip, and what screen readers say for it.
  final String Function(T value) nameOf;
  final String Function(T value) spokenOf;
  final T chosen;
  final ValueChanged<T> onChosen;

  Widget _row() => _ChoicesRow<T>(choices: this);
}

// Quiet lines at a menu's foot that say something and do nothing: `lines` at once, then
// `later`'s once read (none when it fails), as the page menu's last edited and word count.
class MenuNote extends MenuItem {
  const MenuNote({this.lines = const [], this.later});

  final List<String> lines;
  final Future<List<String>>? later;
}

class MenuNoteRows extends StatelessWidget {
  const MenuNoteRows({super.key, required this.note});

  final MenuNote note;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    Widget line(String text) => Padding(
      padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.xxs),
      child: Text(
        text,
        style: TextStyle(fontSize: Font.small, color: palette.muted, height: 1.35),
      ),
    );
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.xs),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          for (final each in note.lines) line(each),
          if (note.later case final later?)
            FutureBuilder<List<String>>(
              future: later,
              builder: (context, read) => Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                mainAxisSize: MainAxisSize.min,
                children: [for (final each in read.data ?? const <String>[]) line(each)],
              ),
            ),
        ],
      ),
    );
  }
}

// A menu under (or over, near the bottom) the widget at `context`, or from the window point
// `at` (a right-click's); its entry's action runs after it closes. A null entry draws a
// divider. A menu taller than the room it has scrolls. On a phone it rises as a sheet.
Future<void> showMenuFrom(BuildContext context, List<MenuItem?> entries, {Offset? at}) async {
  final MenuEntry? chosen;
  if (isPhone(context)) {
    chosen = await showSheet<MenuEntry>(context, (_) => _MenuSheet(entries: entries));
  } else {
    final overlay = Overlay.of(context).context.findRenderObject()! as RenderBox;
    final Rect anchor;
    if (at != null) {
      anchor = overlay.globalToLocal(at) & Size.zero;
    } else {
      final box = context.findRenderObject()! as RenderBox;
      anchor = box.localToGlobal(Offset.zero, ancestor: overlay) & box.size;
    }
    chosen = await _pop<MenuEntry>(
      context,
      label: 'Close menu',
      backdrop: Palette.clear,
      // The menu pops itself, as only it knows which way it opens.
      transition: (_, _, _, child) => child,
      builder: (_) => _Menu(anchor: anchor, fromPoint: at != null, entries: entries),
    );
  }
  chosen?.action();
}

// A popover of `width` under (or over, near the bottom) the widget at `context`, named
// `label`, scrolling when taller than its room; on a phone it rises as a sheet. Esc or a
// click outside closes it, and the focus goes back to what opened it.
Future<T?> showPopoverFrom<T>(
  BuildContext context, {
  required String label,
  required WidgetBuilder builder,
  double width = 360,
}) {
  if (isPhone(context)) {
    return showSheet<T>(
      context,
      (context) => _Dismissable(
        child: Semantics(
          scopesRoute: true,
          namesRoute: true,
          explicitChildNodes: true,
          label: label,
          child: SafeArea(
            child: Padding(
              padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
              child: SingleChildScrollView(
                padding: const EdgeInsets.fromLTRB(Space.lg, Space.md, Space.lg, Space.lg),
                child: builder(context),
              ),
            ),
          ),
        ),
      ),
    );
  }
  final overlay = Overlay.of(context).context.findRenderObject()! as RenderBox;
  final box = context.findRenderObject()! as RenderBox;
  final anchor = box.localToGlobal(Offset.zero, ancestor: overlay) & box.size;
  return _pop<T>(
    context,
    label: 'Close',
    backdrop: Palette.clear,
    // The popover pops itself, as only it knows which way it opens.
    transition: (_, _, _, child) => child,
    builder: (context) =>
        _Popover(anchor: anchor, label: label, width: width, child: builder(context)),
  );
}

// Esc closes the route `child` is in.
class _Dismissable extends StatelessWidget {
  const _Dismissable({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {const SingleActivator(LogicalKeyboardKey.escape): () => Navigator.of(context).pop()},
    child: FocusScope(autofocus: true, child: child),
  );
}

class _Popover extends StatelessWidget {
  const _Popover({
    required this.anchor,
    required this.label,
    required this.width,
    required this.child,
  });

  final Rect anchor;
  final String label;
  final double width;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final size = MediaQuery.sizeOf(context);
    final padding = MediaQuery.paddingOf(context);
    final fits = math.min(width, size.width - 2 * Space.sm);
    final left = anchor.left.clamp(
      Space.sm,
      math.max<double>(Space.sm, size.width - fits - Space.sm),
    );
    final below = anchor.bottom + 4 < size.height * 0.6;
    final room =
        (below ? size.height - anchor.bottom - padding.bottom : anchor.top - padding.top) -
        4 -
        Space.sm;
    return Stack(
      children: [
        Positioned(
          left: left,
          top: below ? anchor.bottom + 4 : null,
          bottom: below ? null : size.height - anchor.top + 4,
          width: fits,
          child: PopIn(
            progress: ModalRoute.of(context)!.animation!,
            origin: Alignment(-1, below ? -1 : 1),
            towards: below ? 1 : -1,
            child: _Dismissable(
              child: Semantics(
                scopesRoute: true,
                namesRoute: true,
                explicitChildNodes: true,
                label: label,
                child: Container(
                  constraints: BoxConstraints(maxHeight: room),
                  decoration: BoxDecoration(
                    color: palette.raised,
                    borderRadius: BorderRadius.circular(Space.radius + 2),
                    border: Border.all(color: palette.border),
                    boxShadow: Elevation.raised(palette),
                  ),
                  // A dialog route has no Material of its own; text needs one.
                  child: Material(
                    type: MaterialType.transparency,
                    child: SingleChildScrollView(
                      padding: const EdgeInsets.all(Space.lg),
                      child: child,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

// A menu's width: 220, or its widest entry's label at the reader's text size, within the
// window. Labels only, so a long hint or note wraps rather than widening it.
double _menuWidth(BuildContext context, List<MenuItem?> entries) {
  final scaler = MediaQuery.textScalerOf(context);
  // As the rows' Material sets their text.
  final style = Theme.of(context).textTheme.bodyMedium!.copyWith(fontSize: Font.uiFor(context));
  var widest = 0.0;
  for (final entry in entries) {
    if (entry is! MenuEntry) continue;
    final painter = TextPainter(
      text: TextSpan(text: entry.label, style: style),
      textDirection: Directionality.of(context),
      textScaler: scaler,
      maxLines: 1,
    )..layout();
    final icon = entry.icon == null ? 0.0 : _menuIcon + Space.sm;
    final tick = entry.checked ? _menuIcon : 0.0;
    widest = math.max(widest, painter.width + icon + tick);
    painter.dispose();
  }
  // The row's padding either side, then the card's and its border.
  final width = (widest + 2 * Space.sm + 2 * Space.xs + 2).ceilToDouble();
  final room = MediaQuery.sizeOf(context).width - 2 * Space.lg;
  return math.min(math.max(_menuMinWidth, width), math.max(_menuMinWidth, room));
}

const _menuMinWidth = 220.0;
const _menuIcon = 15.0;

class _Menu extends StatelessWidget {
  const _Menu({required this.anchor, required this.fromPoint, required this.entries});

  final Rect anchor;
  // Opened at a point, so it hangs right of it rather than under a button's right edge.
  final bool fromPoint;
  final List<MenuItem?> entries;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final size = MediaQuery.sizeOf(context);
    final padding = MediaQuery.paddingOf(context);
    final width = _menuWidth(context, entries);
    final left = (fromPoint ? anchor.left : anchor.right - width).clamp(
      Space.sm,
      math.max<double>(Space.sm, size.width - width - Space.sm),
    );
    final below = anchor.bottom + 4 < size.height * 0.6;
    // The height its entries have: the gap to the window's edge, less the card's padding
    // and border.
    final room =
        (below ? size.height - anchor.bottom - padding.bottom : anchor.top - padding.top) -
        4 -
        Space.sm -
        10;
    return Stack(
      children: [
        Positioned(
          left: left,
          top: below ? anchor.bottom + 4 : null,
          bottom: below ? null : size.height - anchor.top + 4,
          width: width,
          child: PopIn(
            progress: ModalRoute.of(context)!.animation!,
            // From the corner at the button's edge or the clicked point.
            origin: Alignment(fromPoint ? -1 : 1, below ? -1 : 1),
            towards: below ? 1 : -1,
            child: FocusScope(
              autofocus: true,
              child: Semantics(
                scopesRoute: true,
                explicitChildNodes: true,
                label: 'Menu',
                child: Container(
                  padding: const EdgeInsets.all(Space.xs),
                  decoration: BoxDecoration(
                    color: palette.raised,
                    borderRadius: BorderRadius.circular(Space.radius),
                    border: Border.all(color: palette.border),
                    boxShadow: Elevation.raised(palette),
                  ),
                  // A dialog route has no Material of its own: without one, text falls back
                  // to the debug style (yellow underlines).
                  child: Material(
                    type: MaterialType.transparency,
                    child: ConstrainedBox(
                      constraints: BoxConstraints(maxHeight: room),
                      child: _MenuBody(entries: entries),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

// A phone's menu: the same rows in a sheet from the bottom, the chosen one ticked.
class _MenuSheet extends StatelessWidget {
  const _MenuSheet({required this.entries});

  final List<MenuItem?> entries;

  @override
  Widget build(BuildContext context) => Semantics(
    scopesRoute: true,
    explicitChildNodes: true,
    label: 'Menu',
    child: SafeArea(
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.md),
        child: _MenuBody(entries: entries),
      ),
    ),
  );
}

// A menu's rows, scrolling when taller than their room. Up and Down move through the
// entries that are on, round from the last to the first; Home and End jump to the ends;
// Escape closes.
class _MenuBody extends StatefulWidget {
  const _MenuBody({required this.entries});

  final List<MenuItem?> entries;

  @override
  State<_MenuBody> createState() => _MenuBodyState();
}

class _MenuBodyState extends State<_MenuBody> {
  // One per entry, null for the rest, so a row keeps its node across builds.
  late final _nodes = [
    for (final entry in widget.entries)
      entry is MenuEntry ? FocusNode(debugLabel: entry.label) : null,
  ];

  // The entries the keyboard stops on, in order.
  List<FocusNode> get _stops => [
    for (final (at, entry) in widget.entries.indexed)
      if (entry is MenuEntry && entry.enabled) _nodes[at]!,
  ];

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (_stops case [final first, ...]) first.requestFocus();
    });
  }

  @override
  void dispose() {
    for (final node in _nodes) {
      node?.dispose();
    }
    super.dispose();
  }

  void _focus(FocusNode node, ScrollPositionAlignmentPolicy policy) {
    node.requestFocus();
    if (node.context case final row?) Scrollable.ensureVisible(row, alignmentPolicy: policy);
  }

  void _move(int by) {
    final stops = _stops;
    if (stops.isEmpty) return;
    final at = stops.indexWhere((node) => node.hasFocus);
    final next = at < 0 ? (by > 0 ? 0 : stops.length - 1) : (at + by) % stops.length;
    _focus(
      stops[next],
      by > 0
          ? ScrollPositionAlignmentPolicy.keepVisibleAtEnd
          : ScrollPositionAlignmentPolicy.keepVisibleAtStart,
    );
  }

  void _end(bool last) {
    final stops = _stops;
    if (stops.isEmpty) return;
    _focus(
      last ? stops.last : stops.first,
      last
          ? ScrollPositionAlignmentPolicy.keepVisibleAtEnd
          : ScrollPositionAlignmentPolicy.keepVisibleAtStart,
    );
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.arrowDown): () => _move(1),
        const SingleActivator(LogicalKeyboardKey.arrowUp): () => _move(-1),
        const SingleActivator(LogicalKeyboardKey.home): () => _end(false),
        const SingleActivator(LogicalKeyboardKey.end): () => _end(true),
        const SingleActivator(LogicalKeyboardKey.escape): () => Navigator.of(context).pop(),
      },
      child: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final (at, entry) in widget.entries.indexed)
              switch (entry) {
                null => Divider(height: 9, thickness: 1, color: palette.border),
                MenuEntry() => _MenuRow(entry: entry, focusNode: _nodes[at]!),
                MenuChoices() => entry._row(),
                MenuNote() => MenuNoteRows(note: entry),
                MenuHeading(:final label) => Padding(
                  padding: const EdgeInsets.fromLTRB(Space.sm, Space.tight, Space.sm, Space.xxs),
                  child: Semantics(
                    header: true,
                    child: Text(
                      label,
                      style: TextStyle(
                        fontSize: Font.small,
                        fontWeight: FontWeight.w500,
                        color: palette.muted,
                      ),
                    ),
                  ),
                ),
              },
          ],
        ),
      ),
    );
  }
}

class _MenuRow extends StatelessWidget {
  const _MenuRow({required this.entry, required this.focusNode});

  final MenuEntry entry;
  final FocusNode focusNode;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final colour = !entry.enabled
        ? palette.faint
        : entry.destructive
        ? palette.error
        : palette.text;
    // Pressable says whether it is on; one node, with the tick, for screen readers.
    return Semantics(
      checked: entry.checked ? true : null,
      child: ConstrainedBox(
        constraints: BoxConstraints(minHeight: minHit(context)),
        child: Pressable(
          focusNode: focusNode,
          onPressed: entry.enabled ? () => Navigator.of(context).pop(entry) : null,
          // A finger's height on a phone.
          padding: EdgeInsets.symmetric(horizontal: Space.sm, vertical: isPhone(context) ? 13 : 7),
          child: Row(
            children: [
              if (entry.icon case final icon?) ...[
                Icon(icon, size: _menuIcon, color: entry.iconColor ?? palette.muted),
                const SizedBox(width: Space.sm),
              ],
              Expanded(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      entry.label,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(fontSize: Font.uiFor(context), color: colour),
                    ),
                    if (entry.hint case final hint?)
                      Text(
                        hint,
                        style: TextStyle(fontSize: Font.small, color: palette.muted, height: 1.3),
                      ),
                  ],
                ),
              ),
              if (entry.value case final value?) ...[
                const SizedBox(width: Space.sm),
                // Shrinks before the label does.
                Flexible(
                  child: Text(
                    value,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: Font.small, color: palette.muted),
                  ),
                ),
              ],
              if (entry.checked) Icon(Icons.check, size: _menuIcon, color: palette.accent),
            ],
          ),
        ),
      ),
    );
  }
}

// A strip of choices in a menu: its label, then the choices; the chosen one moves at once.
class _ChoicesRow<T> extends StatefulWidget {
  const _ChoicesRow({required this.choices});

  final MenuChoices<T> choices;

  @override
  State<_ChoicesRow<T>> createState() => _ChoicesRowState<T>();
}

class _ChoicesRowState<T> extends State<_ChoicesRow<T>> {
  late T _chosen = widget.choices.chosen;

  void _choose(T value) {
    setState(() => _chosen = value);
    widget.choices.onChosen(value);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final choices = widget.choices;
    return Padding(
      padding: EdgeInsets.symmetric(
        horizontal: Space.sm,
        vertical: isPhone(context) ? Space.tight : 3,
      ),
      // The strip goes under its label when the two don't fit side by side.
      child: Wrap(
        alignment: WrapAlignment.spaceBetween,
        crossAxisAlignment: WrapCrossAlignment.center,
        runSpacing: Space.xs,
        children: [
          Text(
            choices.label,
            style: TextStyle(fontSize: Font.uiFor(context), color: palette.text),
          ),
          // Shrinks only where even a line of its own is too narrow (very large text).
          FittedBox(
            fit: BoxFit.scaleDown,
            child: ChoiceStrip<T>(
              label: choices.label,
              values: choices.values,
              nameOf: choices.nameOf,
              spokenOf: choices.spokenOf,
              chosen: _chosen,
              onChosen: _choose,
              compact: true,
            ),
          ),
        ],
      ),
    );
  }
}
