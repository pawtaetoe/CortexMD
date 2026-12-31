// A checkbox: the box fills with the accent and its tick draws in on a spring. AppCheckbox is
// the box alone; AppCheckboxRow is a box with its words, all of it one control. Both are
// Pressables, so they have the focus ring, Enter and Space, and a finger's hit area on a
// phone, and say checked or not to screen readers.
import 'package:flutter/widgets.dart';

import 'pressable.dart';
import 'spring_toggle.dart';
import 'tokens.dart';

const _side = 20.0;

class AppCheckbox extends StatelessWidget {
  const AppCheckbox({
    super.key,
    required this.value,
    required this.onChanged,
    required this.label,
    this.edge,
    this.focusNode,
  });

  final bool value;
  // Null turns the box off.
  final ValueChanged<bool>? onChanged;
  // What screen readers say, as "Done: Call Mum".
  final String label;
  // The box's outline while unchecked; the outline token by default.
  final Color? edge;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) => Semantics(
    checked: value,
    child: Pressable(
      onPressed: onChanged == null ? null : () => onChanged!(!value),
      label: label,
      focusNode: focusNode,
      padding: const EdgeInsets.all(Space.xs),
      child: _Box(value: value, enabled: onChanged != null, edge: edge),
    ),
  );
}

class AppCheckboxRow extends StatelessWidget {
  const AppCheckboxRow({
    super.key,
    required this.value,
    required this.onChanged,
    required this.label,
    this.detail,
    this.focusNode,
  });

  final bool value;
  // Null turns the row off.
  final ValueChanged<bool>? onChanged;
  final String label;
  // A smaller line under the label.
  final String? detail;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final size = Font.uiFor(context);
    final enabled = onChanged != null;
    // One node reading the words, so the box says nothing of its own.
    return MergeSemantics(
      child: Semantics(
        checked: value,
        child: Pressable(
          onPressed: onChanged == null ? null : () => onChanged!(!value),
          focusNode: focusNode,
          padding: const EdgeInsets.all(Space.xs),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              _Box(value: value, enabled: enabled),
              const SizedBox(width: Space.sm),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      label,
                      style: TextStyle(
                        fontSize: size,
                        color: enabled ? palette.text : palette.faint,
                      ),
                    ),
                    if (detail != null)
                      Text(
                        detail!,
                        style: TextStyle(
                          fontSize: Font.small,
                          color: enabled ? palette.muted : palette.faint,
                        ),
                      ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Box extends StatelessWidget {
  const _Box({required this.value, required this.enabled, this.edge});

  final bool value;
  final bool enabled;
  final Color? edge;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final unchecked = enabled ? edge ?? palette.outline : palette.faint;
    // Off, the box has a faint edge and tick and never fills.
    final filled = enabled ? palette.accentFill : palette.faint;
    return SpringToggle(
      on: value,
      builder: (context, t) => Container(
        width: _side,
        height: _side,
        decoration: BoxDecoration(
          color: enabled
              ? Color.lerp(palette.accentFill.withAlpha(0), palette.accentFill, t)
              : null,
          borderRadius: BorderRadius.circular(Space.radiusMark),
          border: Border.all(color: Color.lerp(unchecked, filled, t)!, width: 1.5),
        ),
        child: CustomPaint(
          painter: _Tick(progress: t, colour: enabled ? palette.onAccent : palette.faint),
        ),
      ),
    );
  }
}

// A tick drawn from its start to its end as `progress` runs 0 to 1.
class _Tick extends CustomPainter {
  const _Tick({required this.progress, required this.colour});

  final double progress;
  final Color colour;

  @override
  void paint(Canvas canvas, Size size) {
    if (progress <= 0) return;
    final path = Path()
      ..moveTo(size.width * 0.22, size.height * 0.5)
      ..lineTo(size.width * 0.42, size.height * 0.68)
      ..lineTo(size.width * 0.78, size.height * 0.3);
    final metric = path.computeMetrics().first;
    canvas.drawPath(
      metric.extractPath(0, metric.length * progress.clamp(0.0, 1.0)),
      Paint()
        ..color = colour
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round,
    );
  }

  @override
  bool shouldRepaint(_Tick old) => old.progress != progress || old.colour != colour;
}
