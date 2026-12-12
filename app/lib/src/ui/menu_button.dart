// A button that opens a menu under it (a level, a role, a language): its label ends in a
// chevron, and screen readers hear whether the menu is open while it is.
import 'package:flutter/widgets.dart';

import 'buttons.dart';
import 'popup.dart';

class MenuButton extends StatefulWidget {
  const MenuButton(this.label, {super.key, required this.entries, this.enabled = true, this.name});

  final String label;
  final List<MenuItem?> entries;
  final bool enabled;
  // What the menu picks, said before the label, such as "Role" in "Role: Write".
  final String? name;

  @override
  State<MenuButton> createState() => _MenuButtonState();
}

class _MenuButtonState extends State<MenuButton> {
  var _open = false;

  Future<void> _show() async {
    setState(() => _open = true);
    await showMenuFrom(context, widget.entries);
    if (mounted) setState(() => _open = false);
  }

  @override
  Widget build(BuildContext context) => LabelButton(
    widget.label,
    expanded: _open,
    spoken: switch (widget.name) {
      null => null,
      final name => '$name: ${widget.label}',
    },
    onPressed: widget.enabled ? _show : null,
  );
}
