// What the live GitHub actions share (Phase D): branch, pull request and run writes go straight
// to GitHub, so offline their buttons are off and say why, while comments still queue.
import 'package:flutter/material.dart';

import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/tokens.dart';
import '../settings/settings_parts.dart';
import 'lock_parts.dart';

const needsConnection = 'Needs a connection';

// A button for a live write: off, with the reason, while `offline` or `readOnly`.
class LiveButton extends StatelessWidget {
  const LiveButton(
    this.label, {
    super.key,
    required this.onPressed,
    this.offline = false,
    this.readOnly = false,
    this.busy = false,
    this.tone = ButtonTone.quiet,
  });

  final String label;
  final VoidCallback? onPressed;
  final bool offline;
  // Whether the repository is locked read only; this reason comes before the connection's.
  final bool readOnly;
  final bool busy;
  final ButtonTone tone;

  @override
  Widget build(BuildContext context) {
    final reason = readOnly ? readOnlyTip : (offline ? needsConnection : null);
    final button = LabelButton(
      label,
      tone: tone,
      busy: busy,
      spoken: reason == null
          ? null
          : '$label, ${readOnly ? 'read only' : needsConnection.toLowerCase()}',
      onPressed: reason == null ? onPressed : null,
    );
    return reason == null ? button : Tooltip(message: reason, child: button);
  }
}

// The reason live buttons are off, beside them, with Try again where `onRetry` asks GitHub anew.
class NeedsConnectionNote extends StatelessWidget {
  const NeedsConnectionNote({super.key, this.onRetry});

  final Future<void> Function()? onRetry;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final note = Semantics(
      liveRegion: true,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(AppIcons.offline, size: 14, color: palette.muted),
          const SizedBox(width: Space.xs),
          Flexible(
            child: Text(
              '$needsConnection.',
              style: TextStyle(fontSize: Font.small, color: palette.muted),
            ),
          ),
        ],
      ),
    );
    final retry = onRetry;
    return retry == null ? note : BesideRetry(note, onRetry: retry);
  }
}

// Words with Try again beside them, or under them where there is no room.
class BesideRetry extends StatelessWidget {
  const BesideRetry(this.words, {super.key, required this.onRetry});

  final Widget words;
  final Future<void> Function() onRetry;

  @override
  Widget build(BuildContext context) => Wrap(
    spacing: Space.sm,
    runSpacing: Space.xs,
    crossAxisAlignment: WrapCrossAlignment.center,
    children: [words, _RetryButton(onRetry)],
  );
}

// Try again, busy while it runs.
class _RetryButton extends StatefulWidget {
  const _RetryButton(this.onRetry);

  final Future<void> Function() onRetry;

  @override
  State<_RetryButton> createState() => _RetryButtonState();
}

class _RetryButtonState extends State<_RetryButton> with RunsBusy {
  @override
  Widget build(BuildContext context) =>
      LabelButton('Try again', busy: busy, onPressed: () => runBusy(widget.onRetry));
}
