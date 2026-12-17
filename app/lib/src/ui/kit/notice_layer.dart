// Notices at the bottom of the window (docs/03 §4): what an action did, with Undo or Open
// where it can, and errors in red. Each fades and rises 8 px in over 120 ms (a fade alone
// under reduced motion) and is read out as it shows. A running Notion import shows its
// progress above them.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../state/notices.dart';
import '../layout.dart';
import 'motion.dart';
import 'pressable.dart';
import 'tokens.dart';

class NoticeLayer extends StatelessWidget {
  const NoticeLayer({super.key, required this.notices, required this.importing});

  final Notices notices;
  // Import from Notion's pages done and in all, shown above the notices while it runs.
  final ValueListenable<(int, int)?> importing;

  @override
  Widget build(BuildContext context) {
    return Align(
      alignment: Alignment.bottomCenter,
      child: Padding(
        // Clear of a phone's edges too.
        padding: const EdgeInsets.fromLTRB(Space.md, 0, Space.md, Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            ValueListenableBuilder<(int, int)?>(
              valueListenable: importing,
              builder: (context, progress, _) => AnimatedSwitcher(
                duration: Motion.switchFor(context),
                child: progress == null
                    ? const SizedBox.shrink()
                    : ImportProgressCard(done: progress.$1, total: progress.$2),
              ),
            ),
            ValueListenableBuilder<List<Notice>>(
              valueListenable: notices.shown,
              builder: (context, shown, _) => Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  for (final notice in shown)
                    _NoticeCard(
                      key: ValueKey(notice.id),
                      notice: notice,
                      onAct: () => notices.act(notice),
                      onClose: () => notices.close(notice),
                      onHold: () => notices.pause(notice.id),
                      onRelease: () => notices.resume(notice.id),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

// "Importing from Notion… 120 of 340 pages" over a bar that fills as pages come in.
class ImportProgressCard extends StatelessWidget {
  const ImportProgressCard({super.key, required this.done, required this.total});

  final int done;
  final int total;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final words = total == 0
        ? 'Importing from Notion…'
        : 'Importing from Notion… $done of $total pages';
    return Semantics(
      liveRegion: true,
      label: words,
      child: Container(
        width: double.infinity,
        constraints: const BoxConstraints(maxWidth: 360),
        margin: const EdgeInsets.only(top: Space.sm),
        padding: const EdgeInsets.all(Space.md),
        decoration: BoxDecoration(
          color: palette.raised,
          borderRadius: BorderRadius.circular(Space.radius + 2),
          border: Border.all(color: palette.border),
          boxShadow: Elevation.overlay(palette),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            ExcludeSemantics(
              child: Text(
                words,
                style: TextStyle(fontSize: Font.ui, color: palette.text),
              ),
            ),
            const SizedBox(height: Space.sm),
            ClipRRect(
              borderRadius: BorderRadius.circular(2),
              child: LinearProgressIndicator(
                value: total == 0 ? null : done / total,
                minHeight: 4,
                color: palette.accent,
                backgroundColor: palette.codeFill,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _NoticeCard extends StatefulWidget {
  const _NoticeCard({
    super.key,
    required this.notice,
    required this.onAct,
    required this.onClose,
    required this.onHold,
    required this.onRelease,
  });

  final Notice notice;
  final VoidCallback onAct;
  final VoidCallback onClose;
  // The pointer or focus came onto the card, and left it again.
  final VoidCallback onHold;
  final VoidCallback onRelease;

  @override
  State<_NoticeCard> createState() => _NoticeCardState();
}

// The dismiss button's side: WCAG's 24 px, and a phone's touch target.
const _closeSide = 24.0;
const _closeIcon = 16.0;

class _NoticeCardState extends State<_NoticeCard> with SingleTickerProviderStateMixin {
  late final _in = AnimationController(vsync: this, duration: Motion.overlay)..forward();
  late final _eased = CurvedAnimation(parent: _in, curve: Motion.curve);
  var _hovered = false;
  var _focused = false;

  // The notice's clock stops while either holds it.
  void _hold({bool? hovered, bool? focused}) {
    final before = _hovered || _focused;
    _hovered = hovered ?? _hovered;
    _focused = focused ?? _focused;
    if (before == (_hovered || _focused)) return;
    if (before) {
      widget.onRelease();
    } else {
      widget.onHold();
    }
  }

  @override
  void dispose() {
    _eased.dispose();
    _in.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final notice = widget.notice;
    final error = notice.tone == NoticeTone.error;
    final reduced = Motion.reduced(context);
    return AnimatedBuilder(
      animation: _eased,
      builder: (context, child) => Opacity(
        opacity: _eased.value,
        child: Transform.translate(
          offset: Offset(0, reduced ? 0 : 8 * (1 - _eased.value)),
          child: child,
        ),
      ),
      child: MouseRegion(
        onEnter: (_) => _hold(hovered: true),
        onExit: (_) => _hold(hovered: false),
        child: Focus(
          canRequestFocus: false,
          skipTraversal: true,
          onFocusChange: (focused) => _hold(focused: focused),
          child: Semantics(
            liveRegion: true,
            container: true,
            child: Container(
              constraints: const BoxConstraints(maxWidth: 520, minWidth: 280),
              margin: const EdgeInsets.only(top: Space.sm),
              padding: const EdgeInsets.fromLTRB(Space.lg, Space.sm, Space.sm, Space.sm),
              decoration: BoxDecoration(
                color: palette.raised,
                borderRadius: BorderRadius.circular(Space.radius + 2),
                border: Border.all(color: error ? palette.error : palette.border),
                boxShadow: Elevation.overlay(palette),
              ),
              child: Material(
                type: MaterialType.transparency,
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (error) ...[
                      Icon(Icons.error_outline, size: 16, color: palette.error),
                      const SizedBox(width: Space.sm),
                    ],
                    Flexible(
                      child: Text(
                        notice.words,
                        style: TextStyle(
                          fontSize: Font.ui,
                          height: 1.4,
                          color: error ? palette.error : palette.text,
                        ),
                      ),
                    ),
                    if (notice.actionLabel != null) ...[
                      const SizedBox(width: Space.md),
                      Pressable(
                        onPressed: widget.onAct,
                        child: Text(
                          notice.actionLabel!,
                          style: TextStyle(
                            fontSize: Font.ui,
                            fontWeight: FontWeight.w600,
                            color: palette.link,
                          ),
                        ),
                      ),
                    ],
                    const SizedBox(width: Space.xs),
                    if (notice.closeLabel case final closeLabel?)
                      Pressable(
                        onPressed: widget.onClose,
                        child: Text(
                          closeLabel,
                          style: TextStyle(fontSize: Font.ui, color: palette.muted),
                        ),
                      )
                    else
                      Pressable(
                        onPressed: widget.onClose,
                        label: 'Dismiss',
                        padding: EdgeInsets.all(
                          ((isPhone(context) ? touchTarget : _closeSide) - _closeIcon) / 2,
                        ),
                        child: Icon(Icons.close, size: _closeIcon, color: palette.muted),
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
