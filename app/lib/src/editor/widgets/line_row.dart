// One row of the editor: a line's EditableText (or a read-only block) with its list
// marker, nesting, and the quote and callout bars around it. It rebuilds only when its
// shape changes; typing rebuilds just its EditableText.
import 'dart:convert';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../ui/pressable.dart';
import '../../ui/tokens.dart';
import '../editor_controller.dart';
import '../line_handle.dart';
import '../line_shape.dart';
import '../model/inline.dart';
import '../model/line.dart';
import '../model/selection.dart';
import 'atom_block.dart';
import 'inline_look.dart';

const _headingScale = {1: 1.75, 2: 1.375, 3: 1.125};
const listGutter = 24.0;

class LineRow extends StatefulWidget {
  const LineRow({super.key, required this.editor, required this.lineId});

  final EditorController editor;
  final int lineId;

  @override
  State<LineRow> createState() => _LineRowState();
}

class _LineRowState extends State<LineRow> implements TextSelectionGestureDetectorBuilderDelegate {
  late final LineHandle handle = widget.editor.mount(widget.lineId);
  late final _gestures = _LineGestures(this);

  @override
  GlobalKey<EditableTextState> get editableTextKey => handle.editableKey;

  @override
  bool get forcePressEnabled => false;

  @override
  bool get selectionEnabled => true;

  @override
  void dispose() {
    widget.editor.unmount(handle);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<LineShape>(
      valueListenable: handle.shape,
      builder: (context, shape, _) =>
          LineBody(shape: shape, handle: handle, editor: widget.editor, gestures: _gestures),
    );
  }
}

// A row's layout for one shape; public so render-scope tests can count its rebuilds.
class LineBody extends StatelessWidget {
  const LineBody({
    super.key,
    required this.shape,
    required this.handle,
    required this.editor,
    required this.gestures,
  });

  final LineShape shape;
  final LineHandle handle;
  final EditorController editor;
  final TextSelectionGestureDetectorBuilder gestures;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final gap = shape.gapAbove * Font.body;
    final callout = shape.rails.any((rail) => rail.callout != null);
    // A callout's fill reaches a little above its first line and below its last.
    final inset = callout ? Space.sm : 0.0;
    final listed = shape.marker != Marker.none;
    Widget body = Padding(
      padding: EdgeInsets.only(
        left: (shape.indent - (listed ? 1 : 0)) * listGutter,
        top: shape.joinedAbove ? gap : inset,
        bottom: shape.joinedBelow ? 0 : inset,
      ),
      child: listed
          ? Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                SizedBox(width: listGutter, child: _marker(palette)),
                Expanded(child: _content(context, palette)),
              ],
            )
          : _content(context, palette),
    );
    if (shape.calloutTitle case final title?) {
      body = Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: Space.sm),
            child: _CalloutTitle(
              title: title,
              kind: shape.rails.last.callout ?? '',
              editor: editor,
            ),
          ),
          body,
        ],
      );
    }
    for (final rail in shape.rails.reversed) {
      body = _RailBox(rail: rail, palette: palette, child: body);
    }
    return Padding(
      padding: EdgeInsets.only(top: shape.joinedAbove ? 0 : gap),
      child: body,
    );
  }

  TextStyle _style(BuildContext context, Palette palette) {
    // The page's font from Settings, which EditableText doesn't take from around it.
    final page = DefaultTextStyle.of(context).style;
    final base = TextStyle(
      fontFamily: page.fontFamily,
      fontFamilyFallback: page.fontFamilyFallback,
      fontSize: Font.body,
      height: Font.bodyHeight,
      color: shape.quoted ? palette.muted : palette.text,
    );
    return switch (shape.kind) {
      LineKind.heading => base.copyWith(
        fontSize: Font.body * (_headingScale[shape.level] ?? 1.0),
        fontWeight: FontWeight.w600,
        height: 1.3,
        letterSpacing: -0.01 * Font.body * (_headingScale[shape.level] ?? 1.0),
        color: palette.text,
      ),
      LineKind.code => codeStyle(palette),
      _ when shape.marker == Marker.task && shape.checked => base.copyWith(
        color: palette.muted,
        decoration: TextDecoration.lineThrough,
      ),
      _ => base,
    };
  }

  Widget _content(BuildContext context, Palette palette) {
    if (shape.kind == LineKind.atom) return AtomBlock(node: shape.atom!, selected: handle.selected);
    final editable = gestures.buildGestureDetector(
      behavior: HitTestBehavior.translucent,
      child: MouseRegion(
        cursor: SystemMouseCursors.text,
        child: EditableText(
          key: handle.editableKey,
          controller: handle.controller!,
          focusNode: handle.focusNode!,
          style: _style(context, palette),
          cursorColor: palette.text,
          backgroundCursorColor: palette.faint,
          selectionColor: palette.accent.withAlpha(0x40),
          maxLines: null,
          keyboardType: TextInputType.multiline,
          textInputAction: TextInputAction.newline,
          rendererIgnoresPointer: true,
          showSelectionHandles: false,
          autocorrect: false,
          enableSuggestions: false,
          onTapOutside: (_) {},
        ),
      ),
    );
    return switch (shape.kind) {
      LineKind.code => CodeBox(text: '', label: shape.language, palette: palette, child: editable),
      LineKind.heading => Semantics(header: true, child: editable),
      _ => editable,
    };
  }

  Widget _marker(Palette palette) {
    final base = TextStyle(fontSize: Font.body, height: Font.bodyHeight, color: palette.muted);
    return switch (shape.marker) {
      Marker.number => Text('${shape.number}.', style: base),
      Marker.task => Align(
        alignment: Alignment.topLeft,
        child: Pressable(
          onPressed: () => editor.toggleTask(shape.item!),
          label: shape.checked ? 'Done' : 'Not done',
          padding: const EdgeInsets.all(2),
          radius: Space.xs,
          child: Semantics(
            checked: shape.checked,
            child: Icon(
              shape.checked ? Icons.check_box_outlined : Icons.check_box_outline_blank,
              size: 18,
              color: shape.checked ? palette.accent : palette.faint,
            ),
          ),
        ),
      ),
      _ => Text('•', style: base),
    };
  }
}

// Clicks and drags in a line, as EditableText's own, but reaching across lines: a drag
// into another line, or a Shift+click there, selects across them.
class _LineGestures extends TextSelectionGestureDetectorBuilder {
  _LineGestures(this._row) : super(delegate: _row);

  final _LineRowState _row;
  var _extended = false;

  EditorController get _editor => _row.widget.editor;

  int get _id => _row.widget.lineId;

  @override
  void onTapDown(TapDragDownDetails details) {
    final selection = _editor.selection;
    _extended =
        HardwareKeyboard.instance.isShiftPressed &&
        selection != null &&
        (selection.isCrossLine || selection.base.line != _id);
    if (_extended) {
      final at = _editor.positionAt(details.globalPosition);
      if (at != null) _editor.extendTo(at);
      return;
    }
    super.onTapDown(details);
  }

  @override
  void onSingleTapUp(TapDragUpDetails details) {
    if (_extended) return;
    super.onSingleTapUp(details);
  }

  @override
  void onDragSelectionStart(TapDragStartDetails details) {
    super.onDragSelectionStart(details);
    editableText.requestKeyboard();
    _editor.dragStarted(DocPosition(_id, renderEditable.selection?.baseOffset ?? 0));
  }

  @override
  void onDragSelectionUpdate(TapDragUpdateDetails details) {
    if (_editor.dragged(details.globalPosition)) return;
    super.onDragSelectionUpdate(details);
  }
}

class _RailBox extends StatelessWidget {
  const _RailBox({required this.rail, required this.palette, required this.child});

  final Rail rail;
  final Palette palette;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final callout = rail.callout;
    final bar = callout == null ? palette.quoteRail : palette.callout(callout).withAlpha(115);
    return Container(
      decoration: BoxDecoration(
        color: callout == null ? null : palette.sidebar,
        border: Border(left: BorderSide(color: bar, width: 3)),
      ),
      padding: EdgeInsets.only(left: Space.lg, right: callout == null ? 0 : Space.lg),
      child: child,
    );
  }
}

// A callout's title, read as Markdown through md-codec, or its kind's name when it has none.
class _CalloutTitle extends StatelessWidget {
  const _CalloutTitle({required this.title, required this.kind, required this.editor});

  final String title;
  final String kind;
  final EditorController editor;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final style = TextStyle(
      fontSize: Font.body,
      height: Font.bodyHeight,
      fontWeight: FontWeight.w600,
      color: palette.text,
    );
    final named = kind.isEmpty ? 'Note' : kind[0].toUpperCase() + kind.substring(1).toLowerCase();
    final inline = title.isEmpty ? Inline.plain(named) : _inlineOf(title);
    const look = NoteInlineLook();
    return Row(
      children: [
        Icon(Icons.info_outline, size: 17, color: palette.callout(kind)),
        const SizedBox(width: 6),
        Expanded(
          child: Text.rich(
            TextSpan(
              style: style,
              children: [
                for (final run in inline.runs)
                  run.atom != null && run.text == atomChar
                      ? look.atom(context, run, style)
                      : TextSpan(
                          text: run.text,
                          style: run.marks.isEmpty ? null : look.markStyle(context, run.marks),
                        ),
              ],
            ),
          ),
        ),
      ],
    );
  }

  Inline _inlineOf(String markdown) {
    final doc = (jsonDecode(editor.codec.docOf(markdown)) as Map).cast<String, Object?>();
    final first = (doc['content'] as List?)?.firstOrNull;
    return first is Map ? Inline.fromJson(first['content'] as List?) : Inline.plain(markdown);
  }
}
