// A job's log (Phase D): the sections GitHub groups it in, each folding away, the failed one
// open with its first error line in view and every error line marked. Only the rows on screen
// are built, so a 2 MB log opens as fast as a short one. A running job reads again each time
// the run does (every 5 s while its tab shows).
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/github_live.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../layout.dart';
import '../kit/pressable.dart';
import '../settings/settings_parts.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import 'run_parts.dart';
import 'section_parts.dart';

// A row of the flattened log: a section's heading (`line` null) or one of its lines.
typedef _Row = ({int section, int? line});

class LogView extends StatefulWidget {
  const LogView({
    super.key,
    required this.workspace,
    required this.repo,
    required this.job,
    required this.reads,
  });

  final Workspace workspace;
  final String repo;
  final ValueListenable<JobInfo> job;
  // Counts the run's reads; a running job's log is read again on each.
  final ValueListenable<int> reads;

  @override
  State<LogView> createState() => _LogViewState();
}

class _LogViewState extends State<LogView> {
  final _scroll = ScrollController();
  JobLog? _log;
  String? _failure;
  var _reading = true;
  // Whether the last read was made once the job had finished, so it is the whole log.
  var _whole = false;
  var _opened = false;
  final _open = <int>{};
  var _rows = const <_Row>[];
  // The longest line, in characters, for the width the log scrolls sideways to.
  var _widest = 0;
  var _lineHeight = 20.0;
  var _headHeight = 24.0;

  @override
  void initState() {
    super.initState();
    widget.reads.addListener(_followRun);
    _load();
  }

  @override
  void dispose() {
    widget.reads.removeListener(_followRun);
    _scroll.dispose();
    super.dispose();
  }

  void _followRun() {
    if (!_whole && !_reading) _load();
  }

  Future<void> _load() async {
    _reading = true;
    final finished = widget.job.value.status == 'completed';
    try {
      final log = await widget.workspace.backend.github.jobLog(widget.repo, widget.job.value.id);
      if (!mounted) return;
      setState(() {
        final grew = _log != null && log.sections.length > _log!.sections.length;
        _log = log;
        _failure = null;
        _whole = finished;
        _widest = _longest(log);
        if (!_opened) {
          _opened = true;
          _openFirst(log);
        } else if (grew && !finished) {
          _open.add(log.sections.length - 1);
        }
        _rows = _flatten(log);
      });
      if (_scrollTo != null) WidgetsBinding.instance.addPostFrameCallback((_) => _jumpToError());
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    } finally {
      _reading = false;
      if (mounted) setState(() {});
    }
  }

  // The first-error section opens; a running job opens its newest; others stay folded.
  void _openFirst(JobLog log) {
    final error = log.firstError;
    if (error != null) {
      _open.add(error);
    } else if (!_whole && log.sections.isNotEmpty) {
      _open.add(log.sections.length - 1);
    }
  }

  static int _longest(JobLog log) {
    var widest = 0;
    for (final section in log.sections) {
      for (final line in section.lines) {
        widest = math.max(widest, line.text.length + line.depth * 2);
      }
    }
    return widest;
  }

  List<_Row> _flatten(JobLog log) => [
    for (final (at, section) in log.sections.indexed) ...[
      (section: at, line: null),
      if (_open.contains(at))
        for (var line = 0; line < section.lines.length; line++) (section: at, line: line),
    ],
  ];

  // The row of the first error line, which the log scrolls to once.
  int? get _scrollTo {
    final log = _log;
    final error = log?.firstError;
    if (_scrolled || log == null || error == null) return null;
    final at = log.sections[error].lines.indexWhere((line) => line.error);
    final row = _rows.indexWhere((row) => row.section == error && row.line == (at < 0 ? null : at));
    return row < 0 ? null : row;
  }

  var _scrolled = false;

  void _jumpToError() {
    final row = _scrollTo;
    if (row == null || !mounted || !_scroll.hasClients) return;
    _scrolled = true;
    var offset = 0.0;
    for (var at = 0; at < row; at++) {
      offset += _rows[at].line == null ? _headHeight : _lineHeight;
    }
    final position = _scroll.position;
    // A third of the way down, so the lines before it show too.
    final target = offset - position.viewportDimension / 3;
    _scroll.jumpTo(target.clamp(0.0, position.maxScrollExtent));
  }

  void _toggle(int section) {
    setState(() {
      if (!_open.remove(section)) _open.add(section);
      _rows = _flatten(_log!);
    });
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final scaler = MediaQuery.textScalerOf(context);
    _lineHeight = scaler.scale(12) * 1.6;
    _headHeight = math.max(minHit(context), scaler.scale(Font.ui) * 1.8);
    final log = _log;
    if (log == null) {
      return _failure != null
          ? EmptyNotice(
              words: _failure!,
              action: 'Try again',
              onAction: _load,
              icon: Icons.receipt_long_outlined,
            )
          // A list that doesn't scroll, so the skeleton is clipped where the pane is short.
          : ListView(
              physics: const NeverScrollableScrollPhysics(),
              padding: const EdgeInsets.all(Space.md),
              children: const [Skeleton(label: 'Reading the log', rows: 8)],
            );
    }
    if (log.sections.isEmpty) {
      return Padding(
        padding: const EdgeInsets.all(Space.md),
        child: Text(
          'This job’s log is empty.',
          style: TextStyle(fontSize: Font.ui, color: palette.muted),
        ),
      );
    }
    final style = TextStyle(
      fontSize: 12,
      height: 1.3,
      fontFamily: Font.mono,
      fontFamilyFallback: Font.monoFallback,
      color: palette.text,
    );
    final charWidth = _charWidth(context, style);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (log.cut) _CutNote(url: log.url, workspace: widget.workspace),
        if (_failure != null) FailureLine(_failure!),
        Expanded(
          child: LayoutBuilder(
            builder: (context, box) {
              // Wider than the pane when a line is, so a long error scrolls sideways.
              final width = math.max(box.maxWidth, _widest * charWidth + 72);
              return SelectionArea(
                child: SingleChildScrollView(
                  scrollDirection: Axis.horizontal,
                  child: SizedBox(
                    width: width,
                    height: box.maxHeight,
                    child: ListView.builder(
                      controller: _scroll,
                      itemCount: _rows.length,
                      itemExtentBuilder: (at, _) =>
                          _rows[at].line == null ? _headHeight : _lineHeight,
                      itemBuilder: (context, at) {
                        final row = _rows[at];
                        final section = log.sections[row.section];
                        final line = row.line;
                        if (line == null) {
                          return _Heading(
                            section: section,
                            step: widget.job.value.steps.elementAtOrNull(row.section),
                            open: _open.contains(row.section),
                            onToggle: () => _toggle(row.section),
                          );
                        }
                        return _Line(line: section.lines[line], style: style);
                      },
                    ),
                  ),
                ),
              );
            },
          ),
        ),
      ],
    );
  }

  double _charWidth(BuildContext context, TextStyle style) {
    final painter = TextPainter(
      text: TextSpan(text: '0' * 20, style: style),
      textDirection: TextDirection.ltr,
      textScaler: MediaQuery.textScalerOf(context),
    )..layout();
    final width = painter.width / 20;
    painter.dispose();
    return width;
  }
}

class _CutNote extends StatelessWidget {
  const _CutNote({required this.url, required this.workspace});

  final String url;
  final Workspace workspace;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.sm),
      child: Wrap(
        spacing: Space.sm,
        runSpacing: Space.sm,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          Text(
            'Only the last 2 MB of this log is shown.',
            style: TextStyle(fontSize: Font.ui, color: palette.muted),
          ),
          LabelButton('Open full log on github.com', onPressed: () => workspace.openOnGitHub(url)),
        ],
      ),
    );
  }
}

// A section's title with its step's state, folding the section when pressed.
class _Heading extends StatelessWidget {
  const _Heading({
    required this.section,
    required this.step,
    required this.open,
    required this.onToggle,
  });

  final LogSection section;
  final StepInfo? step;
  final bool open;
  final VoidCallback onToggle;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Pressable(
      label: '${section.title}${section.hasError ? ', has errors' : ''}',
      onPressed: onToggle,
      growHit: false,
      padding: const EdgeInsets.symmetric(horizontal: Space.xs),
      child: ExcludeSemantics(
        child: Row(
          children: [
            Icon(open ? Icons.expand_more : Icons.chevron_right, size: 18, color: palette.muted),
            const SizedBox(width: Space.xs),
            if (step case final step?) ...[
              StepIcon(status: step.status, conclusion: step.conclusion),
              const SizedBox(width: Space.sm),
            ],
            Expanded(
              child: Text(
                section.title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: Font.ui,
                  fontWeight: FontWeight.w600,
                  color: section.hasError ? palette.error : palette.text,
                ),
              ),
            ),
            if (section.hasError) Icon(Icons.error_outline, size: 15, color: palette.error),
          ],
        ),
      ),
    );
  }
}

class _Line extends StatelessWidget {
  const _Line({required this.line, required this.style});

  final LogLine line;
  final TextStyle style;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final tones = palette.tones;
    return Container(
      // An error line has a tinted row, a bar and a mark: colour is never the only cue.
      decoration: line.error
          ? BoxDecoration(
              color: tones.red.fill,
              border: Border(left: BorderSide(color: palette.error, width: 3)),
            )
          : null,
      padding: EdgeInsets.only(left: Space.xl + line.depth * 12.0, right: Space.sm),
      child: Row(
        children: [
          if (line.error) ...[
            Semantics(
              container: true,
              label: 'Error',
              child: Icon(Icons.error_outline, size: 13, color: tones.red.ink),
            ),
            const SizedBox(width: Space.xs),
          ],
          Expanded(
            child: Text(
              line.text,
              maxLines: 1,
              softWrap: false,
              overflow: TextOverflow.clip,
              style: line.error ? style.copyWith(color: tones.red.ink) : style,
            ),
          ),
        ],
      ),
    );
  }
}
