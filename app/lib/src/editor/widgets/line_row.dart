// One row of the editor: a line's EditableText (or a read-only block) with its list
// marker, nesting, and the quote and callout bars around it. It rebuilds only when its
// shape changes; typing rebuilds just its EditableText.
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../ui/kit/app_icons.dart';
import '../../ui/kit/flip.dart';
import '../../ui/layout.dart';
import '../../ui/kit/motion.dart';
import '../../ui/kit/pressable.dart';
import '../../ui/kit/selector.dart';
import '../../ui/kit/tokens.dart';
import '../editor_controller.dart';
import '../file_import.dart';
import '../inline_menu.dart';
import '../line_direction.dart';
import '../line_handle.dart';
import '../line_shape.dart';
import '../markdown_codec.dart';
import '../model/inline.dart';
import '../model/line.dart';
import '../model/selection.dart';
import '../reveal_slide.dart';
import 'atom_block.dart';
import 'block_handle.dart';
import 'inline_edges.dart';
import 'line_hint.dart';
import 'line_suggestions.dart';
import 'table_block.dart';
import 'thread_margin.dart';
import 'web_links.dart';
import 'web_pictures.dart';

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
    return RevealShift(
      slide: widget.editor.revealSlide,
      handle: handle,
      onGrow: widget.editor.growRow,
      child: BlockDropTarget(
        editor: widget.editor,
        lineId: widget.lineId,
        child: ValueListenableBuilder<LineShape>(
          valueListenable: handle.shape,
          builder: (context, shape, _) =>
              LineBody(shape: shape, handle: handle, editor: widget.editor, gestures: _gestures),
        ),
      ),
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
    // In a closed toggle: nothing shows.
    if (shape.hidden) return const SizedBox.shrink();
    final palette = Palette.of(context);
    final gap = shape.gapAbove * Font.body;
    final callout = shape.rails.any((rail) => rail.callout != null);
    // A callout's fill reaches a little above its first line and below its last.
    final inset = callout ? Space.sm : 0.0;
    final marked = shape.marker != Marker.none;
    final leading = marked
        ? _marker(palette)
        : (shape.toggle != null ? _caret(context, palette) : null);
    Widget body = Padding(
      padding: EdgeInsetsDirectional.only(
        // A list marker stands in its list's indent; a toggle's caret in front of it.
        start: math.max(
          0,
          (shape.indent - (marked ? 1 : 0)) * listGutter - (_tableLanes(context) ? tableLane : 0),
        ),
        top: shape.joinedAbove ? gap : inset,
        bottom: shape.joinedBelow ? 0 : inset,
      ),
      child: leading != null
          ? Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                SizedBox(width: listGutter, child: leading),
                Expanded(child: _content(context, palette)),
              ],
            )
          : _content(context, palette),
    );
    body = _directed(body);
    if (shape.calloutTitle case final title?) {
      body = Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: Space.sm),
            child: _CalloutTitle(title: title, frame: shape.rails.last.frame, editor: editor),
          ),
          body,
        ],
      );
    }
    for (final rail in shape.rails.reversed) {
      body = _RailBox(rail: rail, palette: palette, child: body);
    }
    final top = shape.calloutTitle != null ? Space.sm : inset;
    final row = _gutters(context, gap, top, body);
    // A row a toggle or fold just showed fades in, once, at its full height, as the rows
    // below slide down. `revealed` changes only while the row is hidden, so the wrapping
    // never comes or goes under a shown row.
    if (!handle.revealed) return row;
    return FlipSlide(generation: 0, fadeIn: true, child: row);
  }

  // A line in Hebrew or Arabic reads right to left, its marker on the right; code stays
  // left to right. Quote bars and the row's gutters keep the page's sides.
  Widget _directed(Widget body) {
    final line = handle.controller;
    if (line == null || shape.kind == LineKind.code) return body;
    return ValueSelector<TextEditingValue, TextDirection?>(
      listenable: line,
      select: (value) => lineDirection(value.text),
      child: body,
      builder: (context, direction, child) =>
          direction == null ? child! : Directionality(textDirection: direction, child: child!),
    );
  }

  // Whether this is a table with bars above and left of it, which take the room around it.
  bool _tableLanes(BuildContext context) =>
      shape.atom?['type'] == 'table' && hasTableLanes(context, editor);

  Widget _gutters(BuildContext context, double gap, double top, Widget body) {
    final review = editor.review;
    final line = handle.controller;
    // An embedded page's lines take the embed's width, with no gutters of their own.
    if (editor.embedded) {
      return Padding(
        padding: EdgeInsets.only(top: shape.joinedAbove ? 0 : gap),
        child: body,
      );
    }
    final lane = _tableLanes(context) ? tableLane : 0.0;
    // A table's row bars stand in the fold slot, so its edge lines up with the text.
    final fold = lane > 0 && shape.indent == 0 && shape.rails.isEmpty
        ? const SizedBox.shrink()
        : _FoldSlot(editor: editor, lineId: handle.lineId, shape: shape);
    return Padding(
      padding: EdgeInsets.only(top: shape.joinedAbove ? 0 : math.max(0, gap - lane)),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Padding(
            padding: EdgeInsets.only(top: top + lane),
            // A page that can't be edited has no handles, only their gutter.
            child: editor.editable
                ? BlockHandle(editor: editor, lineId: handle.lineId)
                : const SizedBox(width: handleGutter),
          ),
          Padding(
            padding: EdgeInsets.only(top: top),
            child: review == null || line == null || !shape.foldable
                ? fold
                : BesideRail(review: review, line: line, child: fold),
          ),
          Expanded(
            child: _BlockTint(
              selected: handle.blockSelected,
              child: review == null || line == null
                  ? body
                  : SuggestionRail(review: review, line: line, child: body),
            ),
          ),
          Padding(
            padding: EdgeInsets.only(top: top),
            child: SizedBox(
              width: threadGutter,
              child: review == null || line == null
                  ? null
                  : ThreadMargin(review: review, line: line),
            ),
          ),
        ],
      ),
    );
  }

  // A toggle's caret: turns down when open; Enter or Space opens and closes it too.
  Widget _caret(BuildContext context, Palette palette) => Align(
    alignment: AlignmentDirectional.topStart,
    child: Pressable(
      onPressed: () => editor.toggleOpen(shape.toggle!),
      label: shape.open ? 'Close toggle' : 'Open toggle',
      padding: const EdgeInsets.all(Space.xxs),
      radius: Space.xs,
      child: Semantics(
        expanded: shape.open,
        // Points along the line's direction when closed, down when open.
        child: Builder(
          builder: (context) {
            final rtl = Directionality.of(context) == TextDirection.rtl;
            return AnimatedRotation(
              turns: shape.open ? (rtl ? -0.25 : 0.25) : 0,
              duration: Motion.colourFor(context),
              curve: Motion.curve,
              child: Icon(
                rtl ? AppIcons.foldCaretRtl : AppIcons.foldCaret,
                size: 20,
                color: palette.muted,
              ),
            );
          },
        ),
      ),
    ),
  );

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
    if (shape.kind == LineKind.atom) {
      return AtomBlock(
        editor: editor,
        lineId: handle.lineId,
        node: shape.atom!,
        selected: handle.selected,
      );
    }
    final line = gestures.buildGestureDetector(
      behavior: HitTestBehavior.translucent,
      child: MouseRegion(
        cursor: SystemMouseCursors.text,
        onHover: editor.review == null ? null : (event) => editor.hoverAt(handle, event.position),
        onExit: editor.review == null ? null : (_) => editor.hoverAt(handle, null),
        child: WebLinks(
          linkAt: (global) => webLinkInLine(handle, global),
          onOpen: editor.onOpenWebLink,
          child: InlineEdges(
            runs: () => handle.controller!.shown.runs,
            review: editor.review,
            line: () => handle.controller!.committed,
            repaint: handle.controller,
            // A line that is one chip (a sub-page's row) grows to it; text keeps even lines.
            child: ValueSelector<TextEditingValue, bool>(
              listenable: handle.controller!,
              select: (value) => value.text == atomChar,
              builder: (context, chip, _) => EditableText(
                key: handle.editableKey,
                controller: handle.controller!,
                focusNode: handle.focusNode!,
                readOnly: !editor.editable,
                style: _style(context, palette),
                strutStyle: chip ? StrutStyle.disabled : null,
                cursorColor: palette.text,
                backgroundCursorColor: palette.faint,
                selectionColor: palette.selected,
                maxLines: null,
                keyboardType: TextInputType.multiline,
                textInputAction: TextInputAction.newline,
                rendererIgnoresPointer: true,
                showSelectionHandles: false,
                autocorrect: false,
                enableSuggestions: false,
                contentInsertionConfiguration: editor.insertContent == null
                    ? null
                    : ContentInsertionConfiguration(
                        onContentInserted: editor.insertContent!,
                        allowedMimeTypes: insertableImages,
                      ),
                onTapOutside: (_) {},
                // The regions around it choose between the text cursor and a link's hand.
                mouseCursor: MouseCursor.defer,
              ),
            ),
          ),
        ),
      ),
    );
    final editable = editor.editable ? LeaveTextHint(focus: handle.focusNode!, child: line) : line;
    final text = switch (shape.kind) {
      LineKind.code => CodeBox(
        text: '',
        label: shape.language,
        palette: palette,
        // With a language it would be saved as code.
        onLabel: editor.editable && !shape.source
            ? (anchor) => editor.openPanel(LanguagePanel(anchor, handle.lineId))
            : null,
        child: editable,
      ),
      LineKind.heading => Semantics(header: true, child: editable),
      // Only a plain paragraph of the page itself, not one in a list, quote, toggle or embed.
      LineKind.paragraph
          when shape.marker == Marker.none &&
              shape.rails.isEmpty &&
              shape.toggle == null &&
              !editor.embedded =>
        LineHint(
          editor: editor,
          handle: handle,
          style: _style(context, palette),
          phone: isPhone(context),
          child: editable,
        ),
      _ => editable,
    };
    final images = editor.webImages;
    final review = editor.review;
    if ((images == null && review == null) || shape.kind == LineKind.code) return text;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        text,
        if (review != null)
          SuggestedWords(
            editor: editor,
            review: review,
            line: handle.controller!,
            style: _style(context, palette),
          ),
        if (images != null) WebPictures(images: images, spot: (line: handle.lineId, cell: -1)),
      ],
    );
  }

  Widget _marker(Palette palette) {
    final base = TextStyle(fontSize: Font.body, height: Font.bodyHeight, color: palette.muted);
    return switch (shape.marker) {
      Marker.number => Text('${shape.number}.', style: base),
      Marker.task => Align(
        alignment: AlignmentDirectional.topStart,
        child: Pressable(
          onPressed: editor.editable ? () => editor.toggleTask(shape.item!) : null,
          label: shape.checked ? 'Done' : 'Not done',
          padding: const EdgeInsets.all(Space.xxs),
          radius: Space.xs,
          child: Semantics(
            checked: shape.checked,
            child: Icon(
              shape.checked ? AppIcons.checkboxOn : AppIcons.checkboxOff,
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
    _editor.tappedAt(_id, details.globalPosition);
  }

  // A right-click on a misspelled word opens its suggestions in place of the usual toolbar.
  Offset? _secondaryAt;

  @override
  void onSecondaryTapDown(TapDownDetails details) {
    _secondaryAt = details.globalPosition;
    super.onSecondaryTapDown(details);
  }

  @override
  void onSecondaryTap() {
    final at = _secondaryAt;
    if (at != null && _editor.openSpellMenu(_id, at)) return;
    super.onSecondaryTap();
  }

  // A long press (a phone's) on a misspelled word opens its suggestions too.
  @override
  void onSingleLongTapStart(LongPressStartDetails details) {
    super.onSingleLongTapStart(details);
    _editor.openSpellMenu(_id, details.globalPosition);
  }

  @override
  void onDragSelectionStart(TapDragStartDetails details) {
    super.onDragSelectionStart(details);
    editableText.requestKeyboard();
    // Where the pointer went down; the line's own selection may not show it yet.
    final at = renderEditable.getPositionForPoint(details.globalPosition).offset;
    _editor.dragStarted(DocPosition(_id, at));
  }

  @override
  void onDragSelectionUpdate(TapDragUpdateDetails details) {
    _editor.edgeScroll?.call(details.globalPosition);
    if (_editor.dragged(details.globalPosition)) return;
    super.onDragSelectionUpdate(details);
  }

  @override
  void onDragSelectionEnd(TapDragEndDetails details) {
    _editor
      ..edgeScroll?.call(null)
      ..dragEnded();
    super.onDragSelectionEnd(details);
  }
}

// A desktop row's slot beside its handle: an H1–H3's fold caret, shown while the pointer is
// over the heading and while it is folded, turned down when open. A phone has no slot; its
// block menu folds.
class _FoldSlot extends StatelessWidget {
  const _FoldSlot({required this.editor, required this.lineId, required this.shape});

  final EditorController editor;
  final int lineId;
  final LineShape shape;

  @override
  Widget build(BuildContext context) {
    if (isPhone(context)) return const SizedBox.shrink();
    if (!shape.foldable) return const SizedBox(width: foldGutter);
    final palette = Palette.of(context);
    final label = shape.folded ? 'Expand section' : 'Collapse section';
    final size = MediaQuery.textScalerOf(context).scale(Font.body) * 1.3;
    final duration = Motion.colourFor(context);
    return ValueSelector<int?, bool>(
      listenable: editor.hoveredLine,
      select: (hovered) => hovered == lineId,
      builder: (context, hovered, child) => AnimatedOpacity(
        opacity: hovered || shape.folded ? 1 : 0,
        duration: duration,
        child: child,
      ),
      child: SizedBox(
        width: foldGutter,
        // The heading's first line, so the caret centres on it.
        height: size * (_headingScale[shape.level] ?? 1.0),
        child: Tooltip(
          message: label,
          child: Pressable(
            onPressed: () => editor.toggleFold(lineId),
            label: label,
            padding: EdgeInsets.zero,
            radius: Space.xs,
            child: Semantics(
              expanded: !shape.folded,
              child: AnimatedRotation(
                turns: shape.folded ? 0 : 0.25,
                duration: duration,
                curve: Motion.curve,
                child: Icon(AppIcons.foldCaret, size: 18, color: palette.muted),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

// The Selected fill behind a row in the blocks selected with Esc; only this rebuilds as it shows.
class _BlockTint extends StatelessWidget {
  const _BlockTint({required this.selected, required this.child});

  final ValueListenable<bool> selected;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final duration = Motion.colourFor(context);
    return ValueListenableBuilder<bool>(
      valueListenable: selected,
      child: child,
      builder: (context, selected, child) => AnimatedContainer(
        duration: duration,
        curve: Motion.curve,
        decoration: BoxDecoration(
          color: selected ? palette.selected : palette.selected.withAlpha(0),
          borderRadius: BorderRadius.circular(Space.radius),
        ),
        child: child,
      ),
    );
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

// A callout's title, read as Markdown through md-codec, or its kind's name when it has none;
// a click opens its kind and title for editing.
class _CalloutTitle extends StatelessWidget {
  const _CalloutTitle({required this.title, required this.frame, required this.editor});

  final String title;
  final Frame frame;
  final EditorController editor;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final kind = frame.attrs?['kind'] as String? ?? '';
    final style = TextStyle(
      fontSize: Font.body,
      height: Font.bodyHeight,
      fontWeight: FontWeight.w600,
      color: palette.text,
    );
    final named = kind.isEmpty ? 'Note' : kind[0].toUpperCase() + kind.substring(1).toLowerCase();
    final inline = title.isEmpty ? Inline.plain(named) : editor.backend.inlineOf(title);
    final look = editor.look;
    return Builder(
      builder: (context) => Pressable(
        label: 'Callout $named, edit its kind and title',
        padding: EdgeInsets.zero,
        onPressed: editor.editable
            ? () {
                final box = context.findRenderObject()! as RenderBox;
                editor.openPanel(CalloutPanel(box.localToGlobal(Offset.zero) & box.size, frame));
              }
            : null,
        child: Row(
          children: [
            Icon(
              _icons[kind.toUpperCase()] ?? AppIcons.calloutNote,
              size: 17,
              color: palette.callout(kind),
            ),
            const SizedBox(width: 6),
            Expanded(
              child: InlineEdges(
                runs: () => inline.runs,
                review: editor.review,
                child: WebLinkText(
                  inline: inline,
                  onOpen: editor.onOpenWebLink,
                  child: Text.rich(
                    TextSpan(
                      style: style,
                      children: [
                        for (final run in inline.runs)
                          run.atom != null && run.text == atomChar
                              ? look.atom(context, run, style)
                              : TextSpan(
                                  text: run.text,
                                  style: run.marks.isEmpty
                                      ? null
                                      : look.markStyle(context, run.marks),
                                ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  static const _icons = {
    'TIP': AppIcons.calloutTip,
    'WARNING': AppIcons.calloutWarning,
    'ERROR': AppIcons.calloutError,
  };
}
