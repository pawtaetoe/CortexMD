// What the live GitHub actions share (Phase D): branch, pull request and run writes go straight
// to GitHub, so offline their buttons are off and say why, while comments still queue.
import 'package:flutter/material.dart';

import '../buttons.dart';
import '../tokens.dart';

const needsConnection = 'Needs a connection';

// A button for a live write: off, with the reason, while `offline`.
class LiveButton extends StatelessWidget {
  const LiveButton(
    this.label, {
    super.key,
    required this.onPressed,
    this.offline = false,
    this.busy = false,
    this.tone = ButtonTone.quiet,
  });

  final String label;
  final VoidCallback? onPressed;
  final bool offline;
  final bool busy;
  final ButtonTone tone;

  @override
  Widget build(BuildContext context) {
    final button = LabelButton(
      label,
      tone: tone,
      busy: busy,
      spoken: offline ? '$label, ${needsConnection.toLowerCase()}' : null,
      onPressed: offline ? null : onPressed,
    );
    return offline ? Tooltip(message: needsConnection, child: button) : button;
  }
}

// The reason live buttons are off, beside them.
class NeedsConnectionNote extends StatelessWidget {
  const NeedsConnectionNote({super.key});

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      liveRegion: true,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(Icons.cloud_off_outlined, size: 14, color: palette.muted),
          const SizedBox(width: Space.xs),
          Text(
            '$needsConnection.',
            style: TextStyle(fontSize: Font.small, color: palette.muted),
          ),
        ],
      ),
    );
  }
}
