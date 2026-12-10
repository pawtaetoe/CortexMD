// Popups over the window (docs/03 §4, Look & Motion): a panel in the middle (dialogs) and a
// menu under the button that opened it. Both grow from 0.98 and fade in over 120 ms, a fade
// alone under reduced motion; Esc or a click outside closes them.
import 'package:flutter/material.dart';

import 'choice_strip.dart';
import 'layout.dart';
import 'motion.dart';
import 'pressable.dart';
import 'tokens.dart';

Widget _grow(BuildContext context, Animation<double> animation, Widget child, Alignment from) {
  final eased = CurvedAnimation(parent: animation, curve: Motion.curve);
  return FadeTransition(
    opacity: eased,
    child: Motion.reduced(context)
        ? child
        : ScaleTransition(
            alignment: from,
            scale: Tween(begin: Motion.menuScale, end: 1.0).animate(eased),
            child: child,
          ),
  );
}

// A phone's sheet rises this share of its height as it fades in.
const _sheetRise = 0.04;

// A dialog panel in the middle of the window, or a full-screen sheet rising from the
// bottom on a phone; what it pops with.
Future<T?> showPanel<T>(BuildContext context, WidgetBuilder builder) {
  final palette = Palette.of(context);
  final phone = isPhone(context);
  return showGeneralDialog<T>(
    context: context,
    barrierDismissible: true,
    barrierLabel: 'Close',
    barrierColor: palette.backdrop,
    transitionDuration: phone ? Motion.view : Motion.overlay,
    transitionBuilder: (context, animation, _, child) => phone
        ? _rise(context, animation, child)
        : _grow(context, animation, child, Alignment.center),
    pageBuilder: (context, _, _) => builder(context),
  );
}

Widget _rise(BuildContext context, Animation<double> animation, Widget child) {
  final eased = CurvedAnimation(parent: animation, curve: Motion.curve);
  return FadeTransition(
    opacity: eased,
    child: Motion.reduced(context)
        ? child
        : SlideTransition(
            position: Tween(begin: const Offset(0, _sheetRise), end: Offset.zero).animate(eased),
            child: child,
          ),
  );
}

// The raised card a panel sits in, named for screen readers; on a phone it fills the
// screen inside the safe area, above the keyboard.
class PanelCard extends StatelessWidget {
  const PanelCard({super.key, required this.label, required this.child, this.width = 420});

  final String label;
  final Widget child;
  final double width;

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
              boxShadow: const [
                BoxShadow(color: Color(0x331C1917), blurRadius: 32, offset: Offset(0, 12)),
              ],
            ),
            child: Material(type: MaterialType.transparency, child: child),
          ),
        ),
      ),
    );
  }
}

// A panel's heading with its close button.
class PanelHeading extends StatelessWidget {
  const PanelHeading(this.title, {super.key, required this.onClose});

  final String title;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final phone = isPhone(context);
    return Row(
      children: [
        Expanded(
          child: Semantics(
            header: true,
            child: Text(
              title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: Font.body + 2,
                fontWeight: FontWeight.w600,
                color: palette.text,
              ),
            ),
          ),
        ),
        Pressable(
          onPressed: onClose,
          label: 'Close',
          padding: EdgeInsets.all(phone ? 10 : 4),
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
    this.enabled = true,
    this.value,
    this.hint,
  });

  final String label;
  final VoidCallback action;
  final bool checked;
  final bool destructive;
  final IconData? icon;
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
      padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 2),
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
// divider. A menu taller than the room it has scrolls.
Future<void> showMenuFrom(BuildContext context, List<MenuItem?> entries, {Offset? at}) async {
  final overlay = Overlay.of(context).context.findRenderObject()! as RenderBox;
  final Rect anchor;
  if (at != null) {
    anchor = overlay.globalToLocal(at) & Size.zero;
  } else {
    final box = context.findRenderObject()! as RenderBox;
    anchor = box.localToGlobal(Offset.zero, ancestor: overlay) & box.size;
  }
  final chosen = await showGeneralDialog<MenuEntry>(
    context: context,
    barrierDismissible: true,
    barrierLabel: 'Close menu',
    barrierColor: const Color(0x00000000),
    transitionDuration: Motion.overlay,
    transitionBuilder: (context, animation, _, child) =>
        _grow(context, animation, child, at != null ? Alignment.topLeft : Alignment.topCenter),
    pageBuilder: (context, _, _) => _Menu(anchor: anchor, fromPoint: at != null, entries: entries),
  );
  chosen?.action();
}

class _Menu extends StatelessWidget {
  const _Menu({required this.anchor, required this.fromPoint, required this.entries});

  final Rect anchor;
  // Opened at a point, so it hangs right of it rather than under a button's right edge.
  final bool fromPoint;
  final List<MenuItem?> entries;

  static const _width = 220.0;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final size = MediaQuery.sizeOf(context);
    final padding = MediaQuery.paddingOf(context);
    final left = (fromPoint ? anchor.left : anchor.right - _width).clamp(
      Space.sm,
      size.width - _width - Space.sm,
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
          width: _width,
          child: FocusScope(
            autofocus: true,
            child: Semantics(
              scopesRoute: true,
              explicitChildNodes: true,
              label: 'Menu',
              child: Container(
                padding: const EdgeInsets.all(4),
                decoration: BoxDecoration(
                  color: palette.raised,
                  borderRadius: BorderRadius.circular(Space.radius),
                  border: Border.all(color: palette.border),
                  boxShadow: const [
                    BoxShadow(color: Color(0x261C1917), blurRadius: 20, offset: Offset(0, 6)),
                  ],
                ),
                // A dialog route has no Material of its own: without one, text falls back
                // to the debug style (yellow underlines).
                child: Material(
                  type: MaterialType.transparency,
                  child: ConstrainedBox(
                    constraints: BoxConstraints(maxHeight: room),
                    child: SingleChildScrollView(
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          for (final (at, entry) in entries.indexed)
                            switch (entry) {
                              null => Divider(height: 9, thickness: 1, color: palette.border),
                              MenuEntry() => _MenuRow(
                                entry: entry,
                                autofocus: at == entries.indexWhere((each) => each is MenuEntry),
                              ),
                              MenuChoices() => entry._row(),
                              MenuNote() => MenuNoteRows(note: entry),
                              MenuHeading(:final label) => Padding(
                                padding: const EdgeInsets.fromLTRB(Space.sm, 6, Space.sm, 2),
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

class _MenuRow extends StatefulWidget {
  const _MenuRow({required this.entry, required this.autofocus});

  final MenuEntry entry;
  final bool autofocus;

  @override
  State<_MenuRow> createState() => _MenuRowState();
}

class _MenuRowState extends State<_MenuRow> {
  final _node = FocusNode();

  @override
  void initState() {
    super.initState();
    if (widget.autofocus) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _node.requestFocus();
      });
    }
  }

  @override
  void dispose() {
    _node.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final entry = widget.entry;
    final colour = !entry.enabled
        ? palette.faint
        : entry.destructive
        ? palette.error
        : palette.text;
    return Semantics(
      checked: entry.checked ? true : null,
      child: Pressable(
        focusNode: _node,
        onPressed: entry.enabled ? () => Navigator.of(context).pop(entry) : null,
        // A finger's height on a phone.
        padding: EdgeInsets.symmetric(horizontal: Space.sm, vertical: isPhone(context) ? 13 : 7),
        child: Row(
          children: [
            if (entry.icon case final icon?) ...[
              Icon(icon, size: 15, color: palette.muted),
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
                    style: TextStyle(fontSize: Font.ui, color: colour),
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
            if (entry.checked) Icon(Icons.check, size: 15, color: palette.accent),
          ],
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
      padding: EdgeInsets.symmetric(horizontal: Space.sm, vertical: isPhone(context) ? 6 : 3),
      // The strip goes under its label when the two don't fit side by side.
      child: Wrap(
        alignment: WrapAlignment.spaceBetween,
        crossAxisAlignment: WrapCrossAlignment.center,
        runSpacing: Space.xs,
        children: [
          Text(
            choices.label,
            style: TextStyle(fontSize: Font.ui, color: palette.text),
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
