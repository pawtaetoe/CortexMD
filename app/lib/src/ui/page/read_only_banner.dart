// A strip above a view that can't be changed, saying why (React's "Read-only." banners): the
// vault's over everything, a space's or a share's over its page.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../kit/app_icons.dart';
import '../kit/tokens.dart';

class ReadOnlyBanner extends StatelessWidget {
  const ReadOnlyBanner({super.key, required this.reason});

  final String reason;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      liveRegion: true,
      container: true,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: Space.xl, vertical: Space.snug),
        decoration: BoxDecoration(
          border: Border(bottom: BorderSide(color: palette.border)),
        ),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Icon(
              AppIcons.locked,
              size: MediaQuery.textScalerOf(context).scale(16),
              color: palette.muted,
            ),
            const SizedBox(width: Space.sm),
            Expanded(
              child: Text.rich(
                TextSpan(
                  children: [
                    const TextSpan(
                      text: 'Read-only. ',
                      style: TextStyle(fontWeight: FontWeight.w600),
                    ),
                    TextSpan(text: reason),
                  ],
                ),
                style: TextStyle(fontSize: Font.small, color: palette.text, height: 1.4),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

// The vault's banner while it is read-only; nothing otherwise.
class VaultReadOnlyBanner extends StatelessWidget {
  const VaultReadOnlyBanner({super.key, required this.readOnly});

  final ValueListenable<bool> readOnly;

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<bool>(
      valueListenable: readOnly,
      builder: (context, locked, _) =>
          locked ? const ReadOnlyBanner(reason: _vaultWords) : const SizedBox.shrink(),
    );
  }
}

// The React app's words for it, which say what still works.
const _vaultWords =
    'A newer version of CortexMD made these notes, so you can read and search them here '
    'but not change them. Update CortexMD to edit them.';
