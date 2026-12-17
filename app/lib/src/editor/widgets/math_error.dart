// Why a formula won't draw: plain words first, and RaTeX's own words behind "Details".
import 'package:flutter/widgets.dart';

import '../../ui/kit/motion.dart';
import '../../ui/kit/pressable.dart';
import '../../ui/kit/tokens.dart';
import '../reveal_slide.dart';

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
    return Column(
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
                onPressed: () {
                  if (!_open) RevealShift.grow(context);
                  setState(() => _open = !_open);
                },
                padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.xxs),
                child: Text(
                  _open ? 'Hide details' : 'Details',
                  style: TextStyle(fontSize: Font.small, color: palette.muted),
                ),
              ),
          ],
        ),
        if (detail != null)
          Reveal(
            open: _open,
            child: Text(
              detail,
              style: TextStyle(fontSize: Font.small, color: palette.muted),
            ),
          ),
      ],
    );
  }
}
