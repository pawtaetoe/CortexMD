// An event's popover (shared calendars, Phase E3), opened from its chip by a tap or Enter:
// its title, when, its calendar with the calendar's swatch, who added and last changed it
// (read from the server once open; none on Local), the comments on the whole page with a
// reply box (queued while offline; none for Can view), and Open page and Delete to the Bin.
import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../core/backend.dart';
import '../../editor/review.dart';
import '../../editor/widgets/threads_panel.dart';
import '../../rust/api/page.dart';
import '../../rust/api/review.dart';
import '../../rust/api/spaces.dart';
import '../../rust/api/views.dart';
import '../../state/page_actions.dart';
import '../../state/page_paths.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../github/github_words.dart';
import '../popup.dart';
import '../skeleton.dart';
import '../spaces/changes_view.dart';
import '../tokens.dart';

Future<void> showEventPopover(BuildContext anchor, Workspace workspace, CalendarEvent event) =>
    showPopoverFrom<void>(
      anchor,
      label: event.title,
      builder: (_) => EventPopover(workspace: workspace, event: event),
    );

// A calendar's swatch by its colour's name; stone for My events or a name not known.
// Stand-ins until the swatches join tokens.dart (Phase E2), the one place to repoint.
Color calendarSwatch(String? color) => switch (color) {
  'red' => const Color(0xFFEF4444),
  'orange' => const Color(0xFFF97316),
  'amber' => const Color(0xFFF59E0B),
  'green' => const Color(0xFF22C55E),
  'teal' => const Color(0xFF14B8A6),
  'blue' => const Color(0xFF3B82F6),
  'violet' => const Color(0xFF8B5CF6),
  'pink' => const Color(0xFFEC4899),
  _ => Hue.stone400,
};

// What the user may do on an event: comment on it, and move it to the Bin.
typedef EventAccess = ({bool comments, bool bins});

class EventPopover extends StatefulWidget {
  const EventPopover({super.key, required this.workspace, required this.event});

  final Workspace workspace;
  final CalendarEvent event;

  @override
  State<EventPopover> createState() => _EventPopoverState();
}

class _EventPopoverState extends State<EventPopover> {
  final _reply = TextEditingController();
  final _reviewText = ValueNotifier('');
  late final Future<String?> _attribution = _attribute();
  // Null until the page and its calendar are read.
  PageReview? _review;
  CalendarInfo? _calendar;
  EventAccess? _access;
  String? _readFailure;
  var _rev = '';

  CalendarEvent get _event => widget.event;
  bool get _local => sideOf(_event.path) == 'local';

  @override
  void initState() {
    super.initState();
    _read();
  }

  @override
  void dispose() {
    _review?.dispose();
    _reviewText.dispose();
    _reply.dispose();
    super.dispose();
  }

  Future<void> _read() async {
    final backend = widget.workspace.backend;
    try {
      final page = await backend.readPage(_event.path);
      final calendars = await backend.calendars();
      if (!mounted) return;
      final calendar = calendars.where((each) => each.path == _event.calendar).firstOrNull;
      final access = _accessOn(calendar);
      _rev = page.note.rev;
      _reviewText.value = page.note.review;
      setState(() {
        _calendar = calendar;
        _access = access;
        _review = PageReview(
          backend: backend,
          path: _event.path,
          rights: PageRights(
            access: backend.pageRights(_event.path).access,
            startsThreads: access.comments,
          ),
          review: _reviewText,
          write: _write,
        );
      });
    } on Object catch (error) {
      if (mounted) setState(() => _readFailure = failureWords(error));
    }
  }

  // A calendar's level says what its members may do; My events follows the page's side.
  EventAccess _accessOn(CalendarInfo? calendar) {
    if (calendar != null) {
      final level = calendar.level;
      return (
        comments: !_local && level != CalendarLevel.view,
        bins: level == CalendarLevel.owner || level == CalendarLevel.edit,
      );
    }
    final rights = widget.workspace.backend.pageRights(_event.path);
    return (
      comments: sideOf(_event.path) == 'server' || rights.startsThreads,
      bins: rights.access == EditAccess.edit,
    );
  }

  // A comment's write from the page's rev; the page it leaves is the one shown.
  Future<void> _write(Future<PageDoc> Function(String rev) write) async {
    final page = await write(_rev);
    _rev = page.note.rev;
    _reviewText.value = page.note.review;
  }

  // "Added by Jo · Changed by Mum, 2 hours ago" from the server's changes to the page, newest
  // first; null on Local, offline, or with no change of its own.
  Future<String?> _attribute() async {
    if (_local) return null;
    final List<SpaceChange> changes;
    try {
      changes = await widget.workspace.backend.calendarChanges(_event.path);
    } on Object {
      return null;
    }
    final own = [
      for (final change in changes)
        if (change.path == _event.path) change,
    ];
    if (own.isEmpty) return null;
    final newest = own.first;
    final at = DateTime.fromMillisecondsSinceEpoch(newest.at * 1000, isUtc: true);
    final ago = agoWords(at.toIso8601String(), DateTime.now());
    // A full page may stop short of the change that made the event.
    if (changes.length >= _changesPage) return 'Changed by ${whoChanged(newest)}, $ago';
    final added = 'Added by ${whoChanged(own.last)}';
    return own.length == 1 ? '$added, $ago' : '$added · Changed by ${whoChanged(newest)}, $ago';
  }

  static const _changesPage = 50;

  Future<void> _send() async {
    final review = _review;
    final text = _reply.text.trim();
    if (review == null || text.isEmpty) return;
    final thread = review.threads.value.where((each) => each.onPage).firstOrNull;
    final sent = thread == null
        ? await review.start('', text)
        : await review.reply(thread.id, text);
    if (sent && mounted) _reply.clear();
  }

  void _openPage() {
    Navigator.of(context).pop();
    widget.workspace.openPage(_event.path, _event.title);
  }

  Future<void> _bin() async {
    final workspace = widget.workspace;
    Navigator.of(context).pop();
    await workspace.binPage(_event.path);
    await workspace.calendar.reload();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final muted = TextStyle(fontSize: Font.ui, height: 1.4, color: palette.muted);
    final small = TextStyle(fontSize: Font.small, height: 1.4, color: palette.muted);
    final calendar = _calendar;
    final access = _access;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        PanelHeading(_event.title, onClose: () => Navigator.of(context).pop()),
        const SizedBox(height: Space.sm),
        _Detail(
          lead: Icon(Icons.schedule, size: 16, color: palette.faint),
          child: Text(_when(context), style: muted),
        ),
        const SizedBox(height: Space.xs),
        _Detail(
          lead: Container(
            width: 10,
            height: 10,
            decoration: BoxDecoration(
              color: calendarSwatch(calendar?.color),
              shape: BoxShape.circle,
            ),
          ),
          // The calendar's name until its page is read, which is mostly the same.
          child: Text(
            calendar?.title ?? _calendarName(_event.calendar),
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: muted,
          ),
        ),
        if (!_local)
          FutureBuilder<String?>(
            future: _attribution,
            builder: (context, read) {
              if (read.connectionState != ConnectionState.done) {
                return const Padding(
                  padding: EdgeInsets.only(left: 24),
                  child: Skeleton(label: 'Reading who changed it', rows: 1, lineHeight: 12),
                );
              }
              final words = read.data;
              if (words == null) return const SizedBox.shrink();
              return Padding(
                padding: const EdgeInsets.only(left: 24, top: Space.xs),
                child: Text(words, style: small),
              );
            },
          ),
        const SizedBox(height: Space.lg),
        Semantics(
          header: true,
          child: Text(
            'Comments',
            style: small.copyWith(fontWeight: FontWeight.w600, color: palette.text),
          ),
        ),
        if (_readFailure case final failure?)
          Padding(
            padding: const EdgeInsets.only(top: Space.sm),
            child: Text(
              'Couldn’t read the comments. $failure',
              style: muted.copyWith(color: palette.error),
            ),
          )
        else if (_review case final review?)
          _Comments(
            review: review,
            reply: (access?.comments ?? false) ? _reply : null,
            onSend: _send,
          )
        else
          const Skeleton(label: 'Reading comments', rows: 2, lineHeight: 14),
        const SizedBox(height: Space.lg),
        Row(
          children: [
            if (access?.bins ?? false) LabelButton('Delete', onPressed: _bin),
            const Spacer(),
            LabelButton('Open page', tone: ButtonTone.primary, onPressed: _openPage),
          ],
        ),
      ],
    );
  }

  // "Thursday, December 17, 2026, 09:30–10:30", or the first and last days of a longer one.
  String _when(BuildContext context) {
    final words = MaterialLocalizations.of(context);
    final day = words.formatFullDate(dayToUtc(_event.date));
    if (isMultiDay(_event)) return '$day – ${words.formatFullDate(dayToUtc(_event.end))}';
    final time = _event.time;
    if (time == null) return '$day, all day';
    final end = _event.endTime;
    return end == null ? '$day, $time' : '$day, $time–$end';
  }
}

// A calendar's name from its page's path; My events for none.
String _calendarName(String? path) =>
    path == null ? 'My events' : path.split(RegExp('[/:]')).last.replaceFirst(RegExp(r'\.md$'), '');

// A detail line with its icon or swatch in a fixed lead, so the text lines up.
class _Detail extends StatelessWidget {
  const _Detail({required this.lead, required this.child});

  final Widget lead;
  final Widget child;

  @override
  Widget build(BuildContext context) => Row(
    children: [
      SizedBox(
        width: 24,
        child: Align(alignment: Alignment.centerLeft, child: lead),
      ),
      Expanded(child: child),
    ],
  );
}

// The whole-page threads' comments, what the last answer did, and the reply box when
// `reply` is given.
class _Comments extends StatelessWidget {
  const _Comments({required this.review, required this.reply, required this.onSend});

  final PageReview review;
  final TextEditingController? reply;
  final VoidCallback onSend;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final small = TextStyle(fontSize: Font.small, height: 1.4, color: palette.muted);
    final reply = this.reply;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ValueListenableBuilder<List<ReviewThread>>(
          valueListenable: review.threads,
          builder: (context, threads, _) {
            final onPage = [
              for (final thread in threads)
                if (thread.onPage) thread,
            ];
            if (onPage.isEmpty) {
              return Padding(
                padding: const EdgeInsets.only(top: Space.xs),
                child: Text('No comments yet.', style: small),
              );
            }
            return Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (final thread in onPage) ThreadComments(review: review, thread: thread),
              ],
            );
          },
        ),
        ValueListenableBuilder(
          valueListenable: review.note,
          builder: (context, note, _) => note == null
              ? const SizedBox.shrink()
              : Semantics(
                  liveRegion: true,
                  child: Padding(
                    padding: const EdgeInsets.only(top: Space.sm),
                    child: Text(
                      note.words,
                      style: small.copyWith(color: note.problem ? palette.error : palette.muted),
                    ),
                  ),
                ),
        ),
        if (reply != null) ...[
          const SizedBox(height: Space.md),
          ReplyField(controller: reply, hint: 'Add a comment', onSubmitted: onSend),
          const SizedBox(height: Space.sm),
          ValueListenableBuilder<bool>(
            valueListenable: review.busy,
            builder: (context, busy, _) => Align(
              alignment: Alignment.centerRight,
              child: LabelButton('Comment', busy: busy, onPressed: onSend),
            ),
          ),
        ],
      ],
    );
  }
}
