// A name on one line, cut at its end where it doesn't fit; under the pointer a tooltip then shows
// it whole. Screen readers hear it whole either way.
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

class CutText extends StatefulWidget {
  const CutText(this.text, {super.key, this.style});

  final String text;
  final TextStyle? style;

  @override
  State<CutText> createState() => _CutTextState();
}

class _CutTextState extends State<CutText> {
  final _words = GlobalKey();
  // Read as the pointer comes, so a row costs nothing more to lay out.
  var _cut = false;

  void _measure() {
    final words = _words.currentContext?.findRenderObject();
    final cut = words is RenderParagraph && words.didExceedMaxLines;
    if (cut != _cut) setState(() => _cut = cut);
  }

  @override
  Widget build(BuildContext context) => MouseRegion(
    opaque: false,
    onEnter: (_) => _measure(),
    child: Tooltip(
      message: _cut ? widget.text : '',
      excludeFromSemantics: true,
      // Only the pointer shows it: on touch a long press lifts the row or tab.
      triggerMode: TooltipTriggerMode.manual,
      child: Text(
        widget.text,
        key: _words,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: widget.style,
      ),
    ),
  );
}
