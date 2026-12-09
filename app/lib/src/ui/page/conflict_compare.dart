// Compare versions (docs/03 §2, Overlap; React's ConflictCompare): the note beside the copy
// of your edits kept when they overlapped, to keep one. A sheet slides 12 px in from the
// right over 160 ms (a fade alone under reduced motion). Esc, × or a click outside closes it
// keeping both, except while a keep runs. Either keep moves the copy to the Bin.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../core/backend.dart';
import '../../rust/api/app.dart';
import '../../rust/api/spaces.dart';
import '../buttons.dart';
import '../diff_hunk.dart';
import '../motion.dart';
import '../pressable.dart';
import '../tokens.dart';

enum KeptSide { mine, theirs }

const _sheet = Duration(milliseconds: 160);
const _sheetWidth = 720.0;

// Read out before each line, so a side doesn't hang on its colour.
const _spoken = {'removed': 'Theirs:', 'added': 'Yours:'};

const _stale =
    'The page or your copy changed while this was open, so nothing was changed. Here they are '
    'as they are now.';

// Shows the sheet over the window until a keep is done or it is closed.
// - `compare()`: the hunks, removed lines theirs and added lines yours.
// - `keep(side)`: keeps one side and bins the copy; throws a BridgeError when it can't.
Future<void> showConflictCompare(
  BuildContext context, {
  required String title,
  required Future<List<List<DiffLine>>> Function() compare,
  required Future<void> Function(KeptSide side) keep,
}) {
  final palette = Palette.of(context);
  return showGeneralDialog<void>(
    context: context,
    barrierDismissible: false,
    barrierLabel: 'Close compare',
    barrierColor: palette.backdrop,
    transitionDuration: _sheet,
    transitionBuilder: (context, animation, _, child) {
      final eased = CurvedAnimation(parent: animation, curve: Motion.curve);
      return FadeTransition(
        opacity: eased,
        child: Motion.reduced(context)
            ? child
            : AnimatedBuilder(
                animation: eased,
                builder: (context, child) => Transform.translate(
                  offset: Offset(12 * (1 - eased.value), 0),
                  child: child,
                ),
                child: child,
              ),
      );
    },
    pageBuilder: (context, _, _) => ConflictCompare(title: title, compare: compare, keep: keep),
  );
}

class ConflictCompare extends StatefulWidget {
  const ConflictCompare({
    super.key,
    required this.title,
    required this.compare,
    required this.keep,
  });

  final String title;
  final Future<List<List<DiffLine>>> Function() compare;
  final Future<void> Function(KeptSide side) keep;

  @override
  State<ConflictCompare> createState() => _ConflictCompareState();
}

class _ConflictCompareState extends State<ConflictCompare> {
  late Future<List<List<DiffLine>>> _hunks = widget.compare();
  KeptSide? _keeping;
  String? _failure;

  bool get _busy => _keeping != null;

  void _close() {
    if (!_busy) Navigator.of(context).pop();
  }

  Future<void> _keep(KeptSide side) async {
    if (_busy) return;
    setState(() {
      _keeping = side;
      _failure = null;
    });
    try {
      await widget.keep(side);
      if (mounted) Navigator.of(context).pop();
    } on Object catch (error) {
      if (!mounted) return;
      final stale = error is BridgeError && error.code == 'STALE_REV';
      setState(() {
        _keeping = null;
        _failure = stale ? _stale : 'Couldn’t keep that version. ${failureWords(error)}';
        if (stale) _hunks = widget.compare();
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Stack(
      children: [
        // A click outside closes it, as Esc does.
        Positioned.fill(
          child: GestureDetector(behavior: HitTestBehavior.opaque, onTap: _close),
        ),
        Align(
          alignment: Alignment.centerRight,
          child: CallbackShortcuts(
            bindings: {const SingleActivator(LogicalKeyboardKey.escape): _close},
            child: FocusScope(
              autofocus: true,
              child: Semantics(
                scopesRoute: true,
                namesRoute: true,
                explicitChildNodes: true,
                label: 'Compare versions',
                child: Container(
                  width: double.infinity,
                  constraints: const BoxConstraints(maxWidth: _sheetWidth),
                  decoration: BoxDecoration(
                    color: palette.raised,
                    border: Border(left: BorderSide(color: palette.border)),
                    boxShadow: const [
                      BoxShadow(color: Color(0x331C1917), blurRadius: 32, offset: Offset(0, 12)),
                    ],
                  ),
                  child: Material(
                    type: MaterialType.transparency,
                    child: SafeArea(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          _heading(palette),
                          Divider(height: 1, thickness: 1, color: palette.border),
                          Expanded(
                            child: FutureBuilder<List<List<DiffLine>>>(
                              future: _hunks,
                              builder: (context, snapshot) => _changes(palette, snapshot),
                            ),
                          ),
                          Divider(height: 1, thickness: 1, color: palette.border),
                          _footer(palette),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }

  Widget _heading(Palette palette) => Padding(
    padding: const EdgeInsets.fromLTRB(Space.xl, Space.lg, Space.md, Space.md),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Semantics(
                header: true,
                child: Text(
                  'Compare versions',
                  style: TextStyle(
                    fontSize: Font.body,
                    fontWeight: FontWeight.w600,
                    color: palette.text,
                  ),
                ),
              ),
              Text(
                widget.title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.ui, color: palette.muted),
              ),
            ],
          ),
        ),
        Pressable(
          onPressed: _busy ? null : _close,
          label: 'Close compare',
          padding: const EdgeInsets.all(6),
          child: Icon(Icons.close, size: 18, color: palette.muted),
        ),
      ],
    ),
  );

  Widget _changes(Palette palette, AsyncSnapshot<List<List<DiffLine>>> snapshot) {
    final words = TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted);
    const padding = EdgeInsets.symmetric(horizontal: Space.xl, vertical: Space.lg);
    if (snapshot.hasError) {
      return Padding(
        padding: padding,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Semantics(
              liveRegion: true,
              child: Text(
                'Couldn’t compare the page with your copy. ${failureWords(snapshot.error!)}',
                style: words.copyWith(color: palette.error),
              ),
            ),
            const SizedBox(height: Space.sm),
            LabelButton(
              'Try again',
              onPressed: () => setState(() => _hunks = widget.compare()),
            ),
          ],
        ),
      );
    }
    if (snapshot.connectionState != ConnectionState.done) {
      return const _Skeleton();
    }
    final hunks = snapshot.data!;
    if (hunks.isEmpty) {
      return Padding(
        padding: padding,
        child: Text(
          'Your copy matches the page as it is now. Keep theirs to clear the copy away.',
          style: words,
        ),
      );
    }
    return ListView(
      padding: padding,
      children: [
        Text(
          'Lines marked − (red) are theirs, in the page as it is now. Lines marked + (green) are '
          'yours, in the copy.',
          style: words,
        ),
        const SizedBox(height: Space.sm),
        for (final hunk in hunks) DiffHunk(lines: hunk, spoken: _spoken),
      ],
    );
  }

  Widget _footer(Palette palette) => FutureBuilder<List<List<DiffLine>>>(
    future: _hunks,
    builder: (context, snapshot) {
      final ready = snapshot.connectionState == ConnectionState.done && snapshot.hasData;
      final identical = ready && snapshot.data!.isEmpty;
      final failure = _failure;
      return Padding(
        padding: const EdgeInsets.symmetric(horizontal: Space.xl, vertical: Space.md),
        child: Row(
          children: [
            Expanded(
              child: Semantics(
                liveRegion: failure != null,
                child: Text(
                  failure ?? 'Either way the copy goes to the Bin, where you can restore it.',
                  style: TextStyle(
                    fontSize: Font.small,
                    height: 1.4,
                    color: failure != null ? palette.error : palette.muted,
                  ),
                ),
              ),
            ),
            const SizedBox(width: Space.md),
            LabelButton(
              _keeping == KeptSide.theirs ? 'Keeping…' : 'Keep theirs',
              busy: _busy,
              onPressed: ready ? () => _keep(KeptSide.theirs) : null,
            ),
            const SizedBox(width: Space.sm),
            LabelButton(
              _keeping == KeptSide.mine ? 'Keeping…' : 'Keep mine',
              tone: ButtonTone.primary,
              busy: _busy,
              onPressed: ready && !identical ? () => _keep(KeptSide.mine) : null,
            ),
          ],
        ),
      );
    },
  );
}

// Static bars where the lines will be (no pulse).
class _Skeleton extends StatelessWidget {
  const _Skeleton();

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    const widths = [0.9, 0.7, 0.95, 0.5];
    return Semantics(
      label: 'Comparing',
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: Space.xl, vertical: Space.lg),
        child: Column(
          children: [
            for (final width in widths)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 5),
                child: FractionallySizedBox(
                  alignment: Alignment.centerLeft,
                  widthFactor: width,
                  child: Container(
                    height: 12,
                    decoration: BoxDecoration(
                      color: palette.codeFill,
                      borderRadius: BorderRadius.circular(4),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
