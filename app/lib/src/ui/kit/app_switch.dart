// An on/off switch: the thumb springs across and the track eases to the accent. It is a
// Pressable, so it has the focus ring, Enter and Space, and a finger's hit area on a phone,
// and says on or off to screen readers. Off, it fades like other disabled controls.
import 'package:flutter/widgets.dart';

import 'pressable.dart';
import 'spring_toggle.dart';
import 'tokens.dart';

class AppSwitch extends StatelessWidget {
  const AppSwitch({
    super.key,
    required this.value,
    required this.onChanged,
    this.label,
    this.focusNode,
  });

  final bool value;
  // Null turns the switch off.
  final ValueChanged<bool>? onChanged;
  // What screen readers say when the switch sits beside no text of its own.
  final String? label;
  final FocusNode? focusNode;

  static const _width = 40.0;
  static const _height = 24.0;
  static const _thumb = 18.0;
  static const _inset = (_height - _thumb) / 2;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final enabled = onChanged != null;
    return Semantics(
      toggled: value,
      child: Opacity(
        opacity: enabled ? 1 : Palette.disabledOpacity,
        child: Pressable(
          onPressed: enabled ? () => onChanged!(!value) : null,
          label: label,
          focusNode: focusNode,
          padding: EdgeInsets.zero,
          radius: _height / 2,
          ringOutside: true,
          child: SpringToggle(
            on: value,
            builder: (context, t) => Container(
              width: _width,
              height: _height,
              alignment: Alignment.centerLeft,
              decoration: BoxDecoration(
                color: Color.lerp(palette.faint, palette.accentFill, t),
                borderRadius: BorderRadius.circular(_height / 2),
              ),
              child: Transform.translate(
                offset: Offset(_inset + t * (_width - _thumb - 2 * _inset), 0),
                child: Container(
                  width: _thumb,
                  height: _thumb,
                  decoration: BoxDecoration(color: palette.onAccent, shape: BoxShape.circle),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
