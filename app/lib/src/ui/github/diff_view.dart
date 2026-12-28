// A diff as GitHub shows it (Phase D), for a pull request's files and a commit's: monospace,
// added and removed lines tinted and signed, hunk headers, old and new line numbers. A file of
// more than 400 rows folds behind "Load diff"; a binary or too-large one says so and links to
// github.com. One row per line in a lazy list, so a 5,000-line diff costs a screenful. No
// syntax colouring. With a `review`, a tap on a line number opens a comment under that line and
// a drag over numbers takes a range; the comments and the open box slide the rows below down.
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

import '../../rust/api/github_code.dart';
import '../../state/diff_rows.dart';
import '../../state/review_state.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/flip.dart';
import '../layout.dart';
import '../kit/selector.dart';
import '../kit/tokens.dart';
import 'diff_comments.dart';
import 'status_chip.dart';

TextStyle diffMono(Palette palette, {Color? colour, double size = 12.5}) => TextStyle(
  fontFamily: Font.mono,
  fontFamilyFallback: Font.monoFallback,
  fontSize: size,
  height: 1.5,
  color: colour ?? palette.text,
);

class DiffView extends StatefulWidget {
  const DiffView({super.key, required this.workspace, required this.files, this.review});

  final Workspace workspace;
  final List<DiffFile> files;
  // Set where lines can be commented on: a pull request's files, not a commit's.
  final ReviewState? review;

  @override
  State<DiffView> createState() => _DiffViewState();
}

class _DiffViewState extends State<DiffView> {
  // The long files whose diff was asked for; a review keeps them with the words among them.
  late final _loaded = widget.review?.loaded ?? <String>{};
  late List<DiffItem> _items;
  // The line rows built so far, so a comment coming or going rebuilds none of them: the same
  // widget in the same place is left alone.
  final _lines = <String, Widget>{};
  // Each row's place by key, so the list keeps a row, and what it holds, as rows come in above.
  late Map<String, int> _kept;
  // Bumped when a comment box opens: the rows below it slide down from where they were.
  var _slide = 0;
  int? _slidAfter;
  LineSpan? _composing;

  @override
  void initState() {
    super.initState();
    widget.review?.notes.addListener(_notesChanged);
    // A box that came back with its words doesn't slide in.
    _composing = widget.review?.composer.value;
    _rebuild();
  }

  @override
  void didUpdateWidget(DiffView old) {
    super.didUpdateWidget(old);
    if (old.review != widget.review) {
      old.review?.notes.removeListener(_notesChanged);
      widget.review?.notes.addListener(_notesChanged);
    }
    if (old.files != widget.files || old.review != widget.review) {
      _lines.clear();
      _rebuild();
    }
  }

  @override
  void dispose() {
    widget.review?.notes.removeListener(_notesChanged);
    super.dispose();
  }

  void _rebuild() {
    _items = diffItems(widget.files, _loaded, widget.review?.diffNotes ?? DiffNotes.none);
    _kept = {for (final (at, item) in _items.indexed) item.key: at};
  }

  void _notesChanged() {
    final opened = widget.review?.composer.value;
    setState(_rebuild);
    if (opened == null || opened == _composing) {
      _composing = opened;
      return;
    }
    // FLIP: the rows below the new box are laid out at their new place and drawn at the old
    // one for this frame, then spring down.
    _composing = opened;
    _slide++;
    _slidAfter = _kept[ComposerItem(opened).key];
    WidgetsBinding.instance.addPostFrameCallback((_) => _slidAfter = null);
  }

  void _load(String path) => setState(() {
    _loaded.add(path);
    _rebuild();
  });

  @override
  Widget build(BuildContext context) {
    if (_items.isEmpty) return const SizedBox.shrink();
    final review = widget.review;
    // The room a comment box takes, which the rows below slide down by.
    final slot = composerExtentOf(context) + composerGap;
    return ListView.builder(
      padding: const EdgeInsets.only(bottom: viewBottomRoom),
      itemCount: _items.length,
      findChildIndexCallback: (key) => key is ValueKey<String> ? _kept[key.value] : null,
      itemBuilder: (context, at) {
        final item = _items[at];
        final after = _slidAfter;
        return KeyedSubtree(
          key: ValueKey(item.key),
          child: FlipSlide(
            generation: _slide,
            from: after != null && at > after ? Offset(0, -slot) : Offset.zero,
            fadeIn: item is ComposerItem,
            child: switch (item) {
              FileItem() => _FileHeader(file: item.file),
              NoticeItem() => _Notice(
                words: item.words,
                onOpen: () => widget.workspace.openOnGitHub(item.file.url),
              ),
              FoldItem() => _Fold(lines: item.file.lineCount, onLoad: () => _load(item.file.path)),
              HunkItem() => _HunkHeader(header: item.header),
              LineItem() => _lines.putIfAbsent(
                item.key,
                () => DiffLineRow(path: item.file.path, line: item.line, review: review),
              ),
              ThreadItem() => ThreadCard(
                workspace: widget.workspace,
                review: review!,
                thread: item.comments,
              ),
              PendingItem() => PendingCard(review: review!, pending: item.pending),
              UnplacedItem() => UnplacedCard(
                workspace: widget.workspace,
                review: review!,
                comment: item.comment,
              ),
              ComposerItem() => ComposerCard(
                workspace: widget.workspace,
                review: review!,
                span: item.span,
              ),
            },
          ),
        );
      },
    );
  }
}

// A file's name, what happened to it and how many lines it changed.
class _FileHeader extends StatelessWidget {
  const _FileHeader({required this.file});

  final DiffFile file;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final renamed = file.oldPath;
    final status = switch (file.status) {
      'added' => (Icons.add_circle_outline, 'Added', ChipTone.good),
      'removed' => (Icons.remove_circle_outline, 'Removed', ChipTone.bad),
      'renamed' => (Icons.drive_file_rename_outline, 'Renamed', ChipTone.neutral),
      'copied' => (Icons.copy_outlined, 'Copied', ChipTone.neutral),
      _ => null,
    };
    return Semantics(
      container: true,
      header: true,
      child: Container(
        margin: const EdgeInsets.only(top: Space.lg),
        padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.sm),
        decoration: BoxDecoration(
          color: palette.codeFill,
          border: Border.all(color: palette.border),
          borderRadius: const BorderRadius.vertical(top: Radius.circular(Space.radiusSm)),
        ),
        child: Wrap(
          spacing: Space.sm,
          runSpacing: Space.xs,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            Text(
              renamed == null ? file.path : '$renamed → ${file.path}',
              style: diffMono(palette).copyWith(fontWeight: FontWeight.w600),
            ),
            if (status != null) StatusChip(icon: status.$1, text: status.$2, tone: status.$3),
            if (file.additions > 0)
              Text(
                '+${file.additions}',
                semanticsLabel: '${file.additions} added',
                style: diffMono(palette, colour: palette.ok, size: Font.small),
              ),
            if (file.deletions > 0)
              Text(
                '−${file.deletions}',
                semanticsLabel: '${file.deletions} removed',
                style: diffMono(palette, colour: palette.error, size: Font.small),
              ),
          ],
        ),
      ),
    );
  }
}

// The box a file's diff sits in: its sides, joined to the header above.
BoxDecoration _boxed(Palette palette, {Color? fill}) => BoxDecoration(
  color: fill,
  border: Border(
    left: BorderSide(color: palette.border),
    right: BorderSide(color: palette.border),
    bottom: BorderSide(color: palette.border),
  ),
);

class _Notice extends StatelessWidget {
  const _Notice({required this.words, required this.onOpen});

  final String words;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      padding: const EdgeInsets.all(Space.md),
      decoration: _boxed(palette),
      child: Wrap(
        spacing: Space.md,
        runSpacing: Space.sm,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          Text(
            words,
            style: TextStyle(fontSize: Font.ui, color: palette.muted),
          ),
          LabelButton('View on GitHub', onPressed: onOpen),
        ],
      ),
    );
  }
}

class _Fold extends StatelessWidget {
  const _Fold({required this.lines, required this.onLoad});

  final int lines;
  final VoidCallback onLoad;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      padding: const EdgeInsets.all(Space.md),
      decoration: _boxed(palette),
      child: Wrap(
        spacing: Space.md,
        runSpacing: Space.sm,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          Text(
            'A large diff: $lines lines are folded.',
            style: TextStyle(fontSize: Font.ui, color: palette.muted),
          ),
          LabelButton('Load diff', onPressed: onLoad),
        ],
      ),
    );
  }
}

class _HunkHeader extends StatelessWidget {
  const _HunkHeader({required this.header});

  final String header;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.xs),
      decoration: _boxed(palette, fill: palette.tones.blue.fill.withAlpha(90)),
      child: Text(header, style: diffMono(palette, colour: palette.muted)),
    );
  }
}

// What a line number's hit test finds, to follow a drag from one number to another.
class _Mark {
  const _Mark(this.path, this.side, this.line);

  final String path;
  final String side;
  final int line;
}

// One line of a hunk.
class DiffLineRow extends StatelessWidget {
  const DiffLineRow({super.key, required this.path, required this.line, required this.review});

  final String path;
  final CodeDiffLine line;
  final ReviewState? review;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final (fill, sign, spoken) = switch (line.kind) {
      'add' => (palette.ok.withAlpha(36), '+', 'Added'),
      'del' => (palette.error.withAlpha(30), '−', 'Removed'),
      'note' => (null, '', ''),
      _ => (null, '', 'Unchanged'),
    };
    final number = line.new_ ?? line.old;
    final note = line.kind == 'note';
    final row = Container(
      constraints: BoxConstraints(minHeight: isTouch(context) ? 32 : 0),
      color: fill,
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          _Gutter(path: path, side: sideLeft, number: line.old, review: review),
          _Gutter(path: path, side: sideRight, number: line.new_, review: review),
          SizedBox(
            width: Space.lg,
            child: ExcludeSemantics(
              child: Text(sign, textAlign: TextAlign.center, style: diffMono(palette)),
            ),
          ),
          Expanded(
            child: Padding(
              padding: const EdgeInsets.only(right: Space.md),
              child: Text(
                line.text.isEmpty ? ' ' : line.text,
                semanticsLabel: note
                    ? line.text
                    : '$spoken${number == null ? '' : ' line $number'}: ${line.text}',
                style: diffMono(
                  palette,
                  colour: note ? palette.muted : null,
                ).copyWith(fontStyle: note ? FontStyle.italic : null),
              ),
            ),
          ),
        ],
      ),
    );
    return DecoratedBox(decoration: _boxed(palette), child: row);
  }
}

// A line number, which comments on its line when tapped and takes a range when dragged over
// (held first, on a touch screen, so a swipe still scrolls). 44 px wide (48 on Android).
class _Gutter extends StatefulWidget {
  const _Gutter({
    required this.path,
    required this.side,
    required this.number,
    required this.review,
  });

  final String path;
  final String side;
  final int? number;
  final ReviewState? review;

  @override
  State<_Gutter> createState() => _GutterState();
}

class _GutterState extends State<_Gutter> {
  int? _viewId;

  void _start(BuildContext context) {
    _viewId = View.of(context).viewId;
    _extend(widget.number!, widget.number!);
  }

  void _extend(int from, int to) => widget.review!.selection.value = LineSpan(
    widget.path,
    widget.side,
    from < to ? from : to,
    from < to ? to : from,
  );

  void _follow(Offset at) {
    final viewId = _viewId;
    final start = widget.number;
    if (viewId == null || start == null) return;
    final found = HitTestResult();
    WidgetsBinding.instance.hitTestInView(found, at, viewId);
    for (final entry in found.path) {
      final target = entry.target;
      if (target is RenderMetaData && target.metaData is _Mark) {
        final mark = target.metaData as _Mark;
        // A range stays in one file and on one side.
        if (mark.path == widget.path && mark.side == widget.side) _extend(start, mark.line);
        return;
      }
    }
  }

  void _end() {
    final review = widget.review!;
    final span = review.selection.value;
    if (span != null) beginComment(context, review, span);
    _viewId = null;
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final number = widget.number;
    final review = widget.review;
    final width = isTouch(context) ? touchTarget : 44.0;
    final label = number == null
        ? null
        : Text(
            '$number',
            textAlign: TextAlign.right,
            style: diffMono(
              palette,
              colour: palette.faint,
              size: Font.small,
            ).copyWith(fontFeatures: const [FontFeature.tabularFigures()]),
          );
    if (number == null || review == null) {
      return SizedBox(
        width: width,
        child: Padding(
          padding: const EdgeInsets.only(right: Space.sm),
          child: ExcludeSemantics(child: label),
        ),
      );
    }
    final side = widget.side == sideLeft ? 'old' : 'new';
    void begin() =>
        beginComment(context, review, LineSpan(widget.path, widget.side, number, number));
    return MetaData(
      metaData: _Mark(widget.path, widget.side, number),
      behavior: HitTestBehavior.translucent,
      child: Semantics(
        button: true,
        label: 'Comment on $side line $number',
        excludeSemantics: true,
        onTap: begin,
        child: MouseRegion(
          cursor: SystemMouseCursors.click,
          // A drag and long-press range picker, so not a Pressable; screen readers get the tap.
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            supportedDevices: const {PointerDeviceKind.mouse},
            onPanStart: (_) => _start(context),
            onPanUpdate: (details) => _follow(details.globalPosition),
            onPanEnd: (_) => _end(),
            onPanCancel: () => review.selection.value = null,
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: begin,
              onLongPressStart: (_) => _start(context),
              onLongPressMoveUpdate: (details) => _follow(details.globalPosition),
              onLongPressEnd: (_) => _end(),
              child: ValueSelector<LineSpan?, bool>(
                listenable: review.selection,
                select: (span) => span?.covers(widget.path, widget.side, number) ?? false,
                builder: (context, picked, child) => Container(
                  width: width,
                  padding: const EdgeInsets.only(right: Space.sm),
                  color: picked ? palette.accent.withAlpha(60) : null,
                  child: child,
                ),
                child: label,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
