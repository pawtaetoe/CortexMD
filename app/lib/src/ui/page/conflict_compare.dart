// Compare versions (docs/03 §2, Overlap; React's ConflictCompare): the note beside the copy
// of your edits kept when they overlapped, to keep one. A sheet slides 12 px in from the
// right over `Motion.view` (at once under reduced motion). Esc, × or a click outside closes it
// keeping both, except while a keep runs. Either keep moves the copy to the Bin.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../core/backend.dart';
import '../../rust/api/app.dart';
import '../../rust/api/spaces.dart';
import '../../state/notices.dart';
import '../compared_lines.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/motion.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/scroll_away_header.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';

enum KeptSide { mine, theirs }

const _sheetWidth = 720.0;

const _stale =
    'The page or your copy changed while this was open, so nothing was changed. Here they are '
    'as they are now.';

// Shows the sheet over the window until a keep is done or it is closed.
// - `compare()`: the hunks, removed lines on the page and added lines in the copy.
// - `keep(side)`: keeps one side and bins the copy; throws a BridgeError when it can't.
Future<void> showConflictCompare(
  BuildContext context, {
  required String title,
  required Future<List<List<DiffLine>>> Function() compare,
  required Future<void> Function(KeptSide side) keep,
  Notices? notices,
  Future<String?>? name,
}) {
  final palette = Palette.of(context);
  return showGeneralDialog<void>(
    context: context,
    barrierDismissible: false,
    barrierLabel: 'Close compare',
    barrierColor: palette.backdrop,
    transitionDuration: Motion.switchFor(context),
    transitionBuilder: (context, animation, _, child) {
      final eased = CurvedAnimation(parent: animation, curve: Motion.curve);
      return FadeTransition(
        opacity: eased,
        child: AnimatedBuilder(
          animation: eased,
          builder: (context, child) =>
              Transform.translate(offset: Offset(12 * (1 - eased.value), 0), child: child),
          child: child,
        ),
      );
    },
    pageBuilder: (context, _, _) =>
        ConflictCompare(title: title, compare: compare, keep: keep, notices: notices, name: name),
  );
}

class ConflictCompare extends StatefulWidget {
  const ConflictCompare({
    super.key,
    required this.title,
    required this.compare,
    required this.keep,
    this.notices,
    this.name,
  });

  // The signed-in account, for the copy's mark.
  final Future<String?>? name;
  final String title;
  final Future<List<List<DiffLine>>> Function() compare;
  final Future<void> Function(KeptSide side) keep;
  // Says why a keep was refused once the sheet is closed.
  final Notices? notices;

  @override
  State<ConflictCompare> createState() => _ConflictCompareState();
}

class _ConflictCompareState extends State<ConflictCompare> {
  late Future<List<List<DiffLine>>> _hunks = widget.compare();
  KeptSide? _keeping;
  String? _failure;
  String? _name;
  // Its button takes the focus as the sheet opens; the route gives it back as it closes.
  final _closeFocus = FocusNode(debugLabel: 'Close compare');

  bool get _busy => _keeping != null;

  @override
  void initState() {
    super.initState();
    widget.name?.then((name) {
      if (mounted) setState(() => _name = name);
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _closeFocus.requestFocus();
    });
  }

  @override
  void dispose() {
    _closeFocus.dispose();
    super.dispose();
  }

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
      if (mounted && panelOpen(context)) Navigator.of(context).pop();
    } on Object catch (error) {
      final stale = error is BridgeError && error.code == 'STALE_REV';
      final words = stale ? _stale : 'Couldn’t keep that version. ${failureWords(error)}';
      if (!mounted || !panelOpen(context)) {
        widget.notices?.error(words);
        return;
      }
      setState(() {
        _keeping = null;
        _failure = words;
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
                    boxShadow: Elevation.overlay(palette),
                  ),
                  child: Material(
                    type: MaterialType.transparency,
                    child: SafeArea(
                      child: ScrollAwayHeader(
                        header: _heading(palette),
                        body: Column(
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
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
          focusNode: _closeFocus,
          label: 'Close compare',
          padding: const EdgeInsets.all(Space.tight),
          child: Icon(AppIcons.close, size: 18, color: palette.muted),
        ),
      ],
    ),
  );

  Widget _changes(Palette palette, AsyncSnapshot<List<List<DiffLine>>> snapshot) {
    const padding = EdgeInsets.symmetric(horizontal: Space.xl, vertical: Space.lg);
    if (snapshot.hasError) {
      return Padding(
        padding: padding,
        child: CompareFailed(
          'Couldn’t compare the page with your copy. ${failureWords(snapshot.error!)}',
          onRetry: () => setState(() => _hunks = widget.compare()),
        ),
      );
    }
    if (snapshot.connectionState != ConnectionState.done) {
      return const Padding(
        padding: EdgeInsets.symmetric(horizontal: Space.xl, vertical: Space.lg),
        child: Skeleton(label: 'Comparing', rows: 4, lineHeight: 12),
      );
    }
    final hunks = snapshot.data!;
    if (hunks.isEmpty) {
      return Padding(
        padding: padding,
        child: Text(
          'Your copy matches the page as it is now. Keep the page to clear the copy away.',
          style: comparedWords(palette),
        ),
      );
    }
    return ListView(
      padding: padding,
      children: comparedLines(palette, hunks, OtherText.copy, name: _name),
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
        // The buttons go under the note where they don't fit beside it.
        child: Wrap(
          alignment: WrapAlignment.spaceBetween,
          crossAxisAlignment: WrapCrossAlignment.center,
          spacing: Space.md,
          runSpacing: Space.sm,
          children: [
            Semantics(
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
            Wrap(
              spacing: Space.sm,
              runSpacing: Space.sm,
              children: [
                LabelButton(
                  _keeping == KeptSide.theirs ? 'Keeping…' : 'Keep the page',
                  busy: _busy,
                  onPressed: ready ? () => _keep(KeptSide.theirs) : null,
                ),
                LabelButton(
                  _keeping == KeptSide.mine ? 'Keeping…' : 'Use my copy',
                  tone: ButtonTone.primary,
                  busy: _busy,
                  onPressed: ready && !identical ? () => _keep(KeptSide.mine) : null,
                ),
              ],
            ),
          ],
        ),
      );
    },
  );
}
