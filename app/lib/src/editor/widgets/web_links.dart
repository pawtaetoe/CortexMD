// Web links in the page's text: with Ctrl (⌘) held, the pointer over one is a hand and a click
// opens it. Without the key, every click is the text's own.
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../ui/keys.dart';
import '../line_handle.dart';
import '../model/inline.dart';

// The web link of `inline` drawn at `local`. `near` is the text position closest to it, which
// the right half of a character puts after that character.
String? _linkUnder(
  Inline inline,
  int near,
  Offset local,
  List<TextBox> Function(TextSelection) boxes,
) {
  for (final offset in [near, near - 1]) {
    final link = inline.webLinkAt(offset);
    if (link == null) continue;
    final drawn = boxes(TextSelection(baseOffset: link.start, extentOffset: link.end));
    if (drawn.any((box) => box.toRect().contains(local))) return link.url;
  }
  return null;
}

String? webLinkInLine(LineHandle handle, Offset global) {
  final line = handle.controller;
  final render = handle.render;
  if (line == null || render == null) return null;
  return _linkUnder(
    line.committed,
    render.getPositionForPoint(global).offset,
    render.globalToLocal(global),
    render.getBoxesForSelection,
  );
}

class WebLinks extends StatefulWidget {
  const WebLinks({super.key, required this.linkAt, required this.onOpen, required this.child});

  final String? Function(Offset global) linkAt;
  // None leaves the links as plain text.
  final void Function(String url)? onOpen;
  final Widget child;

  @override
  State<WebLinks> createState() => _WebLinksState();
}

class _WebLinksState extends State<WebLinks> {
  // Where the pointer is, while it is over the text.
  Offset? _pointer;
  var _hand = false;

  @override
  void dispose() {
    HardwareKeyboard.instance.removeHandler(_keyChanged);
    super.dispose();
  }

  void _enter(PointerEvent event) {
    HardwareKeyboard.instance.addHandler(_keyChanged);
    _moved(event);
  }

  void _moved(PointerEvent event) {
    _pointer = event.position;
    _update();
  }

  void _exit(PointerEvent event) {
    HardwareKeyboard.instance.removeHandler(_keyChanged);
    _pointer = null;
    _update();
  }

  bool _keyChanged(KeyEvent event) {
    _update();
    return false;
  }

  void _update() {
    final at = _pointer;
    final hand = at != null && _openableAt(at) != null;
    if (hand != _hand) setState(() => _hand = hand);
  }

  String? _openableAt(Offset global) => commandHeld ? widget.linkAt(global) : null;

  @override
  Widget build(BuildContext context) {
    if (widget.onOpen == null) return widget.child;
    return MouseRegion(
      cursor: _hand ? SystemMouseCursors.click : MouseCursor.defer,
      onEnter: _enter,
      onHover: _moved,
      onExit: _exit,
      child: RawGestureDetector(
        excludeFromSemantics: true,
        gestures: {
          _LinkTap: GestureRecognizerFactoryWithHandlers<_LinkTap>(
            _LinkTap.new,
            (tap) => tap
              ..linkAt = _openableAt
              ..onOpen = widget.onOpen,
          ),
        },
        child: widget.child,
      ),
    );
  }
}

// A click that only takes part when it lands on a link with the key held, so any other click
// reaches the text at once.
class _LinkTap extends TapGestureRecognizer {
  _LinkTap() {
    onTap = () => onOpen?.call(_url!);
  }

  String? Function(Offset global)? linkAt;
  void Function(String url)? onOpen;
  String? _url;

  @override
  bool isPointerAllowed(PointerDownEvent event) {
    if (!super.isPointerAllowed(event)) return false;
    final url = linkAt?.call(event.position);
    if (url == null) return false;
    _url = url;
    return true;
  }
}

// The same for `inline` drawn as one Text.rich, which `child` is.
class WebLinkText extends StatelessWidget {
  const WebLinkText({super.key, required this.inline, required this.onOpen, required this.child});

  final Inline inline;
  final void Function(String url)? onOpen;
  final Widget child;

  @override
  Widget build(BuildContext context) => WebLinks(
    onOpen: inline.hasWebLink ? onOpen : null,
    linkAt: (global) {
      final paragraph = _paragraphIn(context.findRenderObject());
      if (paragraph == null) return null;
      final local = paragraph.globalToLocal(global);
      return _linkUnder(
        inline,
        paragraph.getPositionForOffset(local).offset,
        local,
        paragraph.getBoxesForSelection,
      );
    },
    child: child,
  );

  static RenderParagraph? _paragraphIn(RenderObject? from) {
    if (from == null || from is RenderParagraph) return from as RenderParagraph?;
    RenderParagraph? found;
    from.visitChildren((child) => found ??= _paragraphIn(child));
    return found;
  }
}
