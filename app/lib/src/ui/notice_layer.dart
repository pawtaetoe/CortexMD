// Notices at the bottom of the window (docs/03 §4): what an action did, with Undo or Open
// where it can, and errors in red. Each fades and rises 8 px in over 120 ms (a fade alone
// under reduced motion) and is read out as it shows.
import 'package:flutter/material.dart';

import '../state/notices.dart';
import 'motion.dart';
import 'pressable.dart';
import 'tokens.dart';

class NoticeLayer extends StatelessWidget {
  const NoticeLayer({super.key, required this.notices});

  final Notices notices;

  @override
  Widget build(BuildContext context) {
    return Align(
      alignment: Alignment.bottomCenter,
      child: Padding(
        padding: const EdgeInsets.only(bottom: Space.xl),
        child: ValueListenableBuilder<List<Notice>>(
          valueListenable: notices.shown,
          builder: (context, shown, _) => Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              for (final notice in shown)
                _NoticeCard(
                  key: ValueKey(notice.id),
                  notice: notice,
                  onAct: () => notices.act(notice),
                  onClose: () => notices.dismiss(notice.id),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _NoticeCard extends StatefulWidget {
  const _NoticeCard({super.key, required this.notice, required this.onAct, required this.onClose});

  final Notice notice;
  final VoidCallback onAct;
  final VoidCallback onClose;

  @override
  State<_NoticeCard> createState() => _NoticeCardState();
}

class _NoticeCardState extends State<_NoticeCard> with SingleTickerProviderStateMixin {
  late final _in = AnimationController(vsync: this, duration: Motion.overlay)..forward();
  late final _eased = CurvedAnimation(parent: _in, curve: Motion.curve);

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
            boxShadow: const [
              BoxShadow(color: Color(0x261C1917), blurRadius: 20, offset: Offset(0, 6)),
            ],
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
                Pressable(
                  onPressed: widget.onClose,
                  label: 'Dismiss',
                  padding: const EdgeInsets.all(4),
                  child: Icon(Icons.close, size: 14, color: palette.muted),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
