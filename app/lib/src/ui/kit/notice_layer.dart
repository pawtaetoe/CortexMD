// Notices at the bottom of the window (docs/03 §4): what an action did, with Undo or Open
// where it can, and errors in red. Each fades and rises 8 px in over 120 ms (a fade alone
// under reduced motion) and is read out as it shows. A running Notion import shows its
// progress above them.
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../state/notices.dart';
import '../layout.dart';
import 'app_icons.dart';
import 'app_progress.dart';
import 'key_areas.dart';
import 'motion.dart';
import 'notice_room.dart';
import 'pressable.dart';
import 'tokens.dart';

// Where the layer has no `NoticeHost`, so no room is asked for.
final _noRoom = ValueNotifier<double>(0);

// Above the app's routes, so a notice raised from a dialog, popover or sheet shows over its
// backdrop and can be tapped there; the rest of the window stays tappable around it. Notices
// rise clear of any `NoticeRoom`, as a phone's bottom bar or a sheet's foot.
class NoticeHost extends StatefulWidget {
  const NoticeHost({
    super.key,
    required this.notices,
    required this.importing,
    required this.child,
  });

  // None before the vault is open.
  final Notices? notices;
  final ValueListenable<(int, int)?>? importing;
  final Widget child;

  @override
  State<NoticeHost> createState() => _NoticeHostState();
}

class _NoticeHostState extends State<NoticeHost> {
  final _rooms = NoticeRooms();
  // The layer's own overlay entry, as its buttons' tooltips need an Overlay above them.
  late final _entry = OverlayEntry(
    builder: (context) {
      final notices = widget.notices;
      final importing = widget.importing;
      if (notices == null || importing == null) return const SizedBox.shrink();
      return NoticeLayer(notices: notices, importing: importing);
    },
  );

  @override
  void didUpdateWidget(NoticeHost old) {
    super.didUpdateWidget(old);
    if (widget.notices != old.notices || widget.importing != old.importing) {
      _entry.markNeedsBuild();
    }
  }

  @override
  void dispose() {
    _entry.remove();
    _entry.dispose();
    _rooms.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => NoticeRoomsScope(
    rooms: _rooms,
    child: Stack(
      fit: StackFit.passthrough,
      children: [
        widget.child,
        Positioned.fill(
          child: Overlay(clipBehavior: Clip.none, initialEntries: [_entry]),
        ),
      ],
    ),
  );
}

class NoticeLayer extends StatelessWidget {
  const NoticeLayer({super.key, required this.notices, required this.importing});

  final Notices notices;
  // Import from Notion's pages done and in all, shown above the notices while it runs.
  final ValueListenable<(int, int)?> importing;

  // The one F6 goes to: the newest with an action, else the newest, to dismiss it.
  static Notice _reached(List<Notice> shown) =>
      shown.lastWhere((notice) => notice.actionLabel != null, orElse: () => shown.last);

  @override
  Widget build(BuildContext context) {
    final window = MediaQuery.of(context);
    // What the keyboard and the system's bars take.
    final edge = math.max(window.viewInsets.bottom, window.padding.bottom);
    return Align(
      alignment: Alignment.bottomCenter,
      child: ValueListenableBuilder<double>(
        valueListenable: NoticeRoomsScope.maybeOf(context)?.lift ?? _noRoom,
        builder: (context, room, child) => TweenAnimationBuilder<double>(
          tween: Tween(end: math.min(room, window.size.height * 0.6)),
          duration: Motion.switchFor(context),
          curve: Motion.curve,
          builder: (context, lifted, child) => Padding(
            // Clear of a phone's edges too.
            padding: EdgeInsets.fromLTRB(Space.md, 0, Space.md, Space.xl + math.max(lifted, edge)),
            child: child,
          ),
          child: child,
        ),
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
                    KeyArea(
                      key: ValueKey(notice.id),
                      part: KeyPart.notice,
                      active: notice == _reached(shown),
                      child: _NoticeCard(
                        notice: notice,
                        reached: notice == _reached(shown),
                        onAct: () {
                          KeyAreas.maybeOf(context)?.leaveNotice();
                          notices.act(notice);
                        },
                        onClose: () {
                          KeyAreas.maybeOf(context)?.leaveNotice();
                          notices.close(notice);
                        },
                        onHold: () => notices.pause(notice.id),
                        onRelease: () => notices.resume(notice.id),
                      ),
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
    // Above the app's pages, it brings its own text style.
    return Material(
      type: MaterialType.transparency,
      child: Semantics(
        liveRegion: true,
        label: words,
        child: Container(
          width: double.infinity,
          constraints: const BoxConstraints(maxWidth: 360),
          margin: const EdgeInsets.only(top: Space.sm),
          padding: const EdgeInsets.all(Space.md),
          decoration: BoxDecoration(
            color: palette.raised,
            borderRadius: BorderRadius.circular(Space.radius),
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
              AppProgress.bar(value: total == 0 ? null : done / total),
            ],
          ),
        ),
      ),
    );
  }
}

class _NoticeCard extends StatefulWidget {
  const _NoticeCard({
    required this.notice,
    required this.reached,
    required this.onAct,
    required this.onClose,
    required this.onHold,
    required this.onRelease,
  });

  final Notice notice;
  // Whether F6 goes to this one.
  final bool reached;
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
            hint: widget.reached && notice.actionLabel != null && onComputer(context)
                ? 'Press F6 to go to its button.'
                : null,
            child: Container(
              constraints: const BoxConstraints(maxWidth: 520, minWidth: 280),
              margin: const EdgeInsets.only(top: Space.sm),
              // The words and the action's own padding make up the rest on the left.
              padding: const EdgeInsets.all(Space.sm),
              decoration: BoxDecoration(
                color: palette.raised,
                borderRadius: BorderRadius.circular(Space.radius),
                border: Border.all(color: error ? palette.error : palette.border),
                boxShadow: Elevation.overlay(palette),
              ),
              child: Material(
                type: MaterialType.transparency,
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (error)
                      Padding(
                        padding: const EdgeInsets.only(left: Space.sm),
                        child: Icon(AppIcons.error, size: 16, color: palette.error),
                      ),
                    Flexible(
                      // The action goes under words too long to share a line with it, its label
                      // in line with them.
                      child: Wrap(
                        spacing: Space.md,
                        crossAxisAlignment: WrapCrossAlignment.center,
                        children: [
                          Padding(
                            padding: const EdgeInsets.only(left: Space.sm),
                            child: Text(
                              notice.words,
                              style: TextStyle(
                                fontSize: Font.ui,
                                height: 1.4,
                                color: error ? palette.error : palette.text,
                              ),
                            ),
                          ),
                          if (notice.actionLabel case final action?)
                            Pressable(
                              onPressed: widget.onAct,
                              child: Text(
                                action,
                                style: palette
                                    .linkWords(Font.ui)
                                    .copyWith(fontWeight: FontWeight.w600),
                              ),
                            ),
                        ],
                      ),
                    ),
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
                        child: Icon(AppIcons.close, size: _closeIcon, color: palette.muted),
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
