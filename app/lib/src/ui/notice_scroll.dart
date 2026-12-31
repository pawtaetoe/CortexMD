// The vault's notices in the height they are given, scrolling past it. A computer's scrollbar
// shows at rest; a touch screen has none, so a line under the notices says how many lie below.
import 'package:flutter/material.dart';

import 'kit/app_icons.dart';
import 'kit/motion.dart';
import 'kit/pressable.dart';
import 'kit/tokens.dart';
import 'layout.dart';
import 'page/conflict_notices.dart';

class NoticeScroll extends StatefulWidget {
  const NoticeScroll({super.key, required this.child});

  // Holds the notices, each a `NoticeBox`.
  final Widget child;

  @override
  State<NoticeScroll> createState() => _NoticeScrollState();
}

class _NoticeScrollState extends State<NoticeScroll> {
  final _view = GlobalKey();
  final _notices = GlobalKey();
  // The notices with more than half below the edge.
  var _below = 0;

  List<BuildContext> _hidden() {
    final view = _view.currentContext?.findRenderObject() as RenderBox?;
    final notices = _notices.currentContext;
    if (view == null || !view.hasSize || notices == null) return const [];
    final hidden = <BuildContext>[];
    void visit(Element element) {
      if (element.widget is! NoticeBox) return element.visitChildElements(visit);
      final box = element.findRenderObject()! as RenderBox;
      final middle = box.localToGlobal(box.size.center(Offset.zero), ancestor: view).dy;
      if (middle > view.size.height) hidden.add(element);
    }

    notices.visitChildElements(visit);
    return hidden;
  }

  bool _count(Notification _) {
    if (!mounted) return false;
    final below = _hidden().length;
    if (below != _below) setState(() => _below = below);
    return false;
  }

  void _showNext() {
    final next = _hidden().firstOrNull;
    if (next == null) return;
    Scrollable.ensureVisible(
      next,
      duration: Motion.reduced(context) ? Duration.zero : Motion.reveal,
      curve: Motion.curve,
    );
  }

  @override
  Widget build(BuildContext context) => Column(
    mainAxisSize: MainAxisSize.min,
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Flexible(
        child: ScrollbarTheme(
          data: ScrollbarTheme.of(context)
              .copyWith(thumbVisibility: const WidgetStatePropertyAll(true)),
          child: NotificationListener<ScrollMetricsNotification>(
            onNotification: _count,
            child: NotificationListener<ScrollUpdateNotification>(
              onNotification: _count,
              child: SingleChildScrollView(
                key: _view,
                child: KeyedSubtree(key: _notices, child: widget.child),
              ),
            ),
          ),
        ),
      ),
      if (_below > 0 && isTouch(context)) _More(count: _below, onPressed: _showNext),
    ],
  );
}

class _More extends StatelessWidget {
  const _More({required this.count, required this.onPressed});

  final int count;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Center(
      child: Pressable(
        onPressed: onPressed,
        child: ConstrainedBox(
          constraints: BoxConstraints(minHeight: minHit(context) - 2 * Space.tight),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Flexible(
                child: Text(
                  count == 1 ? '1 more notice' : '$count more notices',
                  style: TextStyle(fontSize: Font.uiFor(context), color: palette.muted),
                ),
              ),
              const SizedBox(width: Space.xs),
              Icon(AppIcons.dropdown, size: 16, color: palette.muted),
            ],
          ),
        ),
      ),
    );
  }
}
