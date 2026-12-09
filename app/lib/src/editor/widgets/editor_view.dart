// The editor: the page's lines in a lazy list at the note's width, under a header (the
// title and properties) and over a footer (the pages linking to it), with its menus, toolbar and review threads floating over it. Rows
// are kept per line, so a change that adds or moves lines rebuilds only the rows it touched.
// A drag near the top or bottom edge scrolls the page; files dropped on it go in.
import 'dart:async';
import 'dart:io';

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';

import '../../ui/layout.dart';
import '../../ui/motion.dart';
import '../../ui/pressable.dart';
import '../../ui/tokens.dart';
import '../editor_controller.dart';
import '../editor_keys.dart';
import '../file_import.dart';
import '../model/selection.dart';
import 'block_handle.dart';
import 'editor_overlay.dart';
import 'inline_look.dart';
import 'keyboard_bar.dart';
import 'line_row.dart';
import 'thread_margin.dart';
import 'threads_panel.dart';

// How near an edge a drag starts the page scrolling, and its fastest step per frame.
const _edge = 56.0;
const _fastest = 18.0;

class EditorView extends StatefulWidget {
  const EditorView({
    super.key,
    required this.editor,
    required this.header,
    this.footer,
    this.files,
  });

  final EditorController editor;
  final Widget header;
  // Below the page's lines (Linked from, Mentioned in), built once it scrolls near.
  final Widget? footer;
  // Takes files dropped on the page; none where it can't be edited.
  final FileImport? files;

  @override
  State<EditorView> createState() => _EditorViewState();
}

class _EditorViewState extends State<EditorView> {
  final _scroll = ScrollController();
  final _rows = <int, Widget>{};
  var _generation = 0;
  Timer? _edgeTimer;
  Offset? _pointer;

  EditorController get _editor => widget.editor;

  @override
  void initState() {
    super.initState();
    _editor
      ..revealIndex = _reveal
      ..edgeScroll = _edgeScroll
      ..keyHandler = (handle, event) => editorKey(_editor, handle, event);
  }

  @override
  void dispose() {
    _edgeTimer?.cancel();
    _editor.edgeScroll = null;
    _scroll.dispose();
    super.dispose();
  }

  // Scrolls near line `index`, whose row isn't built, then to it once it is.
  void _reveal(int index) {
    if (!_scroll.hasClients || index < 0) return;
    final position = _scroll.position;
    final perLine =
        (position.maxScrollExtent + position.viewportDimension) / (_editor.lineCount + 1);
    _scroll.jumpTo((index * perLine).clamp(0.0, position.maxScrollExtent));
    final id = _editor.idAt(index);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _editor.handleOf(id) != null) _editor.reveal(id);
    });
  }

  // A drag at `global` (null: it ended); each frame it stays near an edge the page scrolls,
  // faster nearer the edge.
  void _edgeScroll(Offset? global) {
    _pointer = global;
    if (global == null) {
      _edgeTimer?.cancel();
      _edgeTimer = null;
      return;
    }
    _edgeTimer ??= Timer.periodic(const Duration(milliseconds: 16), (_) => _stepNearEdge());
  }

  void _stepNearEdge() {
    final pointer = _pointer;
    final box = context.findRenderObject() as RenderBox?;
    if (pointer == null || box == null || !box.hasSize || !_scroll.hasClients) return;
    final y = box.globalToLocal(pointer).dy;
    final height = box.size.height;
    final double step;
    if (y < _edge) {
      step = -_fastest * (1 - y.clamp(0.0, _edge) / _edge);
    } else if (y > height - _edge) {
      step = _fastest * (1 - (height - y).clamp(0.0, _edge) / _edge);
    } else {
      return;
    }
    final position = _scroll.position;
    final to = (position.pixels + step).clamp(position.minScrollExtent, position.maxScrollExtent);
    if (to == position.pixels) return;
    position.jumpTo(to);
    // A selection drag reaches the lines scrolled under the still pointer.
    _editor.dragged(pointer);
  }

  Widget _row(int id) =>
      _rows[id] ??= LineRow(key: ValueKey((_editor.generation, id)), editor: _editor, lineId: id);

  // A click below the last line puts the caret at the end of the last text line.
  void _clickBelow() {
    final doc = _editor.document;
    final last = doc.textLineFrom(doc.length - 1, -1);
    if (last >= 0) _editor.moveCaret(DocPosition(doc[last].id, doc[last].length));
  }

  late final Widget _header = _Gutters(child: widget.header);

  late final Widget? _footer = widget.footer == null ? null : _Gutters(child: widget.footer!);

  Future<void> _dropped(DropDoneDetails details) async {
    final files = [
      for (final item in details.files.whereType<DropItemFile>())
        (name: item.name, size: item.length, read: item.readAsBytes),
    ];
    await widget.files?.dropped(files, details.globalPosition);
  }

  @override
  Widget build(BuildContext context) {
    final phone = isPhone(context);
    Widget list = ValueListenableBuilder<int>(
      valueListenable: _editor.layout,
      builder: (context, _, _) {
        if (_generation != _editor.generation) {
          _generation = _editor.generation;
          _rows.clear();
        }
        final doc = _editor.document;
        _rows.removeWhere((id, _) => doc.indexOf(id) < 0);
        return LayoutBuilder(
          builder: (context, constraints) {
            // A phone's page keeps only the handle's gutter and a finger's width of margin.
            final gutter = leftGutter(phone: phone);
            final side = phone
                ? handleGutter + Space.xs
                : ((constraints.maxWidth - NoteWidth.of(context)) / 2).clamp(
                    gutter + Space.xs,
                    double.infinity,
                  );
            return ListView.builder(
              controller: _scroll,
              // The header's save line takes the top 20 of the page's usual 56; each row's
              // block handle (and fold caret) stands in the left margin, its thread icons in
              // the right. On a phone the thread gutter is wider than a finger's margin, so
              // it is the margin.
              padding: EdgeInsets.fromLTRB(
                side - gutter,
                36,
                phone ? 0 : side - threadGutter,
                phone ? keyboardBarHeight : 0,
              ),
              itemCount: _editor.lineCount + (_footer == null ? 2 : 3),
              findChildIndexCallback: (key) {
                if (key is! ValueKey<(int, int)>) return null;
                final (generation, id) = key.value;
                if (generation != _editor.generation) return null;
                final index = doc.indexOf(id);
                return index < 0 ? null : index + 1;
              },
              itemBuilder: (context, index) {
                if (index == 0) return _header;
                if (index > _editor.lineCount + 1) return _footer!;
                if (index > _editor.lineCount) {
                  return GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTap: _clickBelow,
                    child: const SizedBox(height: 120),
                  );
                }
                return _row(_editor.idAt(index - 1));
              },
            );
          },
        );
      },
    );
    // Blocks selected with Esc hold the focus here, around the rows, for their keys.
    list = Focus(
      focusNode: _editor.blocksFocus,
      onKeyEvent: (_, event) => blocksKey(_editor, event),
      child: list,
    );
    final files = widget.files;
    // Widget tests have no OS drop destination to attach to.
    if (files != null && !Platform.environment.containsKey('FLUTTER_TEST')) {
      list = DropTarget(onDragDone: _dropped, child: list);
    }
    final review = _editor.review;
    return EditorScope(
      editor: _editor,
      child: Stack(
        children: [
          Positioned.fill(child: list),
          Positioned.fill(
            child: EditorOverlay(editor: _editor, scroll: _scroll),
          ),
          if (review != null) Positioned.fill(child: ThreadsLayer(review: review)),
          if (phone) Positioned(left: 0, right: 0, bottom: 0, child: KeyboardBar(editor: _editor)),
          if (files != null)
            Positioned(
              left: 0,
              right: 0,
              bottom: Space.lg,
              child: Center(child: _ImportLine(files: files)),
            ),
        ],
      ),
    );
  }
}

// The header or footer in line with the rows' text, past their gutters.
class _Gutters extends StatelessWidget {
  const _Gutters({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => Padding(
    padding: EdgeInsets.only(
      left: leftGutter(phone: isPhone(context)),
      right: threadGutter,
    ),
    child: child,
  );
}

// A file going in, or why it couldn't, in a small card at the page's foot.
class _ImportLine extends StatelessWidget {
  const _ImportLine({required this.files});

  final FileImport files;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<ImportStatus?>(
      valueListenable: files.status,
      builder: (context, status, _) => AnimatedSwitcher(
        duration: Motion.reduced(context) ? Duration.zero : Motion.overlay,
        child: switch (status) {
          null => const SizedBox.shrink(),
          ImportRunning(:final name) => _card(
            palette,
            key: const ValueKey('running'),
            children: [
              SizedBox.square(
                dimension: 14,
                child: CircularProgressIndicator(strokeWidth: 2, color: palette.muted),
              ),
              const SizedBox(width: Space.sm),
              Text(
                'Adding $name…',
                style: TextStyle(fontSize: Font.ui, color: palette.text),
              ),
            ],
          ),
          ImportFailed(:final words) => _card(
            palette,
            key: const ValueKey('failed'),
            children: [
              Icon(Icons.error_outline, size: 16, color: palette.error),
              const SizedBox(width: Space.sm),
              Flexible(
                child: Text(
                  words,
                  style: TextStyle(fontSize: Font.ui, color: palette.error),
                ),
              ),
              const SizedBox(width: Space.sm),
              Pressable(
                label: 'Dismiss',
                onPressed: files.dismiss,
                padding: const EdgeInsets.all(2),
                child: Icon(Icons.close, size: 16, color: palette.muted),
              ),
            ],
          ),
        },
      ),
    );
  }

  Widget _card(Palette palette, {required Key key, required List<Widget> children}) => Semantics(
    key: key,
    liveRegion: true,
    child: Container(
      constraints: const BoxConstraints(maxWidth: 520),
      padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.sm),
      decoration: BoxDecoration(
        color: palette.raised,
        borderRadius: BorderRadius.circular(Space.radius),
        border: Border.all(color: palette.border),
      ),
      child: Row(mainAxisSize: MainAxisSize.min, children: children),
    ),
  );
}
