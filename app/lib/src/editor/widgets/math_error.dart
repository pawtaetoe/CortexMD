// Why a formula won't draw: plain words first, and RaTeX's own words behind "Details".
import 'package:flutter/widgets.dart';

import '../../ui/motion.dart';
import '../../ui/pressable.dart';
import '../../ui/tokens.dart';

class MathError extends StatefulWidget {
  const MathError({super.key, required this.words, this.detail});

  final String words;
  final String? detail;

  @override
  State<MathError> createState() => _MathErrorState();
}

class _MathErrorState extends State<MathError> {
  var _open = false;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final detail = widget.detail;
    return AnimatedSize(
      duration: Motion.reduced(context) ? Duration.zero : Motion.view,
      curve: Motion.curve,
      alignment: Alignment.topLeft,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Wrap(
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: Space.xs,
            children: [
              Text(
                widget.words,
                style: TextStyle(fontSize: Font.small, color: palette.error),
              ),
              if (detail != null)
                Pressable(
                  onPressed: () => setState(() => _open = !_open),
                  padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: 2),
                  child: Text(
                    _open ? 'Hide details' : 'Details',
                    style: TextStyle(fontSize: Font.small, color: palette.muted),
                  ),
                ),
            ],
          ),
          if (detail != null && _open)
            Text(
              detail,
              style: TextStyle(fontSize: Font.small, color: palette.muted),
            ),
        ],
      ),
    );
  }
}
