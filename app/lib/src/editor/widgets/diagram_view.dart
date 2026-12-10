// A Mermaid diagram as merman draws it in Rust on a bridge worker: an SVG of paths in the
// light or dark theme, shown with flutter_svg. Drawn diagrams are kept per source and
// theme; while a changed source draws, the last drawing stays. A diagram that doesn't
// parse, or of a type not drawn, shows its source and why.
import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';

import '../../rust/api/app.dart';
import '../../ui/pressable.dart';
import '../../ui/tokens.dart';
import '../editor_backend.dart';
import 'atom_block.dart';

// Insertion-ordered, so the first key is the least recently used.
final _drawn = <(String, bool), Future<String>>{};
const _kept = 64;

Future<String> drawMermaid(EditorBackend backend, String source, {required bool dark}) {
  final key = (source, dark);
  final kept = _drawn.remove(key);
  if (kept != null) return _drawn[key] = kept;
  if (_drawn.length >= _kept) _drawn.remove(_drawn.keys.first);
  return _drawn[key] = backend.mermaidSvg(source, dark: dark);
}

class DiagramView extends StatefulWidget {
  const DiagramView({super.key, required this.backend, required this.source});

  final EditorBackend backend;
  final String source;

  @override
  State<DiagramView> createState() => _DiagramViewState();
}

class _DiagramViewState extends State<DiagramView> {
  Future<String>? _future;
  (String, bool)? _for;
  String? _svg;
  String? _error;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _draw();
  }

  @override
  void didUpdateWidget(DiagramView old) {
    super.didUpdateWidget(old);
    _draw();
  }

  void _draw() {
    final dark = MediaQuery.platformBrightnessOf(context) == Brightness.dark;
    final key = (widget.source, dark);
    if (key == _for) return;
    _for = key;
    final future = _future = drawMermaid(widget.backend, widget.source, dark: dark);
    future.then(
      (svg) {
        if (mounted && identical(future, _future)) {
          setState(() {
            _svg = svg;
            _error = null;
          });
        }
      },
      onError: (Object error) {
        if (mounted && identical(future, _future)) {
          setState(() => _error = error is BridgeError ? error.message : '$error');
        }
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    if (_error case final error?) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.only(bottom: Space.xs),
            child: Text(
              'This diagram can’t be drawn.',
              style: TextStyle(fontSize: Font.small, color: palette.error),
            ),
          ),
          if (error.isNotEmpty) _Details(text: error, palette: palette),
          CodeBox(text: widget.source, label: 'Mermaid', palette: palette),
        ],
      );
    }
    final svg = _svg;
    return Semantics(
      label: 'Mermaid diagram',
      image: true,
      child: svg == null
          ? SizedBox(
              height: 120,
              child: Center(
                child: Text(
                  'Drawing…',
                  style: TextStyle(fontSize: Font.small, color: palette.faint),
                ),
              ),
            )
          : Center(child: SvgPicture.string(svg, key: ValueKey(svg.hashCode))),
    );
  }
}

// The drawing library's own words, kept behind a "Details" button.
class _Details extends StatefulWidget {
  const _Details({required this.text, required this.palette});

  final String text;
  final Palette palette;

  @override
  State<_Details> createState() => _DetailsState();
}

class _DetailsState extends State<_Details> {
  bool _open = false;

  @override
  Widget build(BuildContext context) {
    final style = TextStyle(fontSize: Font.small, color: widget.palette.muted);
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.xs),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Pressable(
            onPressed: () => setState(() => _open = !_open),
            child: Text(_open ? 'Hide details' : 'Details', style: style),
          ),
          if (_open) Text(widget.text, style: style),
        ],
      ),
    );
  }
}
