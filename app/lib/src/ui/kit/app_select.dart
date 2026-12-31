// A dropdown: the chosen option and a chevron that turns as the menu opens. The options are
// `popup.dart`'s menu (a sheet on a phone), the chosen one ticked; Enter, Space or Down opens
// it. The hit area is a finger's on a touch screen.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'app_icons.dart';
import 'motion.dart';
import 'popup.dart';
import 'pressable.dart';
import 'tokens.dart';
import '../layout.dart';

class AppSelectOption<T> {
  const AppSelectOption(this.value, this.label, {this.icon});

  final T value;
  final String label;
  final IconData? icon;
}

class AppSelect<T> extends StatefulWidget {
  const AppSelect({
    super.key,
    required this.label,
    required this.options,
    required this.onChanged,
    this.value,
    this.placeholder,
    this.icon,
    this.quiet = false,
  });

  // What the dropdown picks, for screen readers ("Status"); the words shown too when no option
  // is chosen and there is no `placeholder`.
  final String label;
  final List<AppSelectOption<T>> options;
  final ValueChanged<T> onChanged;
  // The chosen option's value, or none yet.
  final T? value;
  final String? placeholder;
  // Leads the words, as the plus of an add button.
  final IconData? icon;
  // A faint inline button with no border, in place of a field that fills its width.
  final bool quiet;

  @override
  State<AppSelect<T>> createState() => _AppSelectState<T>();
}

class _AppSelectState<T> extends State<AppSelect<T>> with SingleTickerProviderStateMixin {
  // The chevron's turn, 0 (shut) to 1 (open).
  late final _turn = AnimationController(vsync: this);
  var _open = false;

  AppSelectOption<T>? get _chosen {
    for (final option in widget.options) {
      if (option.value == widget.value) return option;
    }
    return null;
  }

  void _turnTo(double target) {
    if (Motion.reduced(context)) {
      _turn.value = target;
    } else {
      _turn.animateWith(Motion.pop(_turn.value, target, _turn.velocity));
    }
  }

  Future<void> _show() async {
    setState(() => _open = true);
    _turnTo(1);
    await showMenuFrom(context, [
      for (final option in widget.options)
        MenuEntry(
          option.label,
          () => widget.onChanged(option.value),
          checked: option.value == widget.value,
          icon: option.icon,
        ),
    ]);
    if (!mounted) return;
    setState(() => _open = false);
    _turnTo(0);
  }

  @override
  void dispose() {
    _turn.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final chosen = _chosen;
    final shown = chosen?.label ?? widget.placeholder ?? widget.label;
    final quiet = widget.quiet;
    // With nothing to pick it is off: faint with no fill.
    final enabled = widget.options.isNotEmpty;
    final colour = quiet || !enabled
        ? palette.faint
        : (chosen == null ? palette.muted : palette.text);
    final size = quiet ? Font.small : Font.uiFor(context);
    // A field wraps, as names can differ only at their ends.
    final words = Text(
      shown,
      maxLines: quiet ? 1 : null,
      overflow: quiet ? TextOverflow.ellipsis : null,
      style: TextStyle(fontSize: size, color: colour),
    );
    final chevron = RotationTransition(
      turns: Tween<double>(begin: 0, end: 0.5).animate(_turn),
      child: Icon(AppIcons.dropdown, size: quiet ? 14 : 16, color: colour),
    );
    final lead = widget.icon ?? chosen?.icon;
    final content = Row(
      mainAxisSize: quiet ? MainAxisSize.min : MainAxisSize.max,
      children: [
        if (lead != null) ...[
          Icon(lead, size: quiet ? 14 : 15, color: colour),
          const SizedBox(width: Space.xs),
        ],
        if (quiet) Flexible(child: words) else Expanded(child: words),
        const SizedBox(width: Space.xs),
        chevron,
      ],
    );
    final trigger = Pressable(
      onPressed: enabled ? _show : null,
      label: chosen == null ? shown : '${widget.label}: $shown',
      fill: quiet || !enabled ? null : palette.raised,
      padding: quiet
          ? const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.xs)
          : EdgeInsets.symmetric(
              horizontal: Space.md,
              vertical: isPhone(context) ? Space.md : Space.snug,
            ),
      child: ExcludeSemantics(child: content),
    );
    return Semantics(
      expanded: _open,
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.arrowDown): () {
            if (!_open && widget.options.isNotEmpty) _show();
          },
        },
        child: quiet
            ? trigger
            : DecoratedBox(
                // Over the fill, which would hide it.
                position: DecorationPosition.foreground,
                decoration: BoxDecoration(
                  border: Border.all(color: enabled ? palette.outline : palette.faint),
                  borderRadius: BorderRadius.circular(Space.radius),
                ),
                child: trigger,
              ),
      ),
    );
  }
}
