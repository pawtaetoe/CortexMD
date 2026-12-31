// The hands line under a page's title (docs/design.md, Signature): when a person and an agent
// last wrote. From local history, so 30 days and this device only; synced and outside writes
// are neither hand.
import 'dart:async';

import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../core/backend.dart';
import '../../editor/widgets/keep_place.dart';
import '../../editor/page_changes.dart';
import '../../state/day_clock.dart';
import '../kit/hands.dart';
import '../kit/tokens.dart';

// When each hand last wrote; null where history doesn't say. `name` is the person's account.
typedef LastHands = ({DateTime? person, DateTime? agent, String? name});

const LastHands _unknown = (person: null, agent: null, name: null);

// The signed-in account, for its mark's initial; null when signed out or unreadable.
Future<String?> signedInName(Backend backend) async {
  try {
    return await backend.signedInUser();
  } on Object {
    return null;
  }
}

// Plain words for a write by neither hand, which gets no mark; null for any other.
String? otherHand(String actor) => switch (actor) {
  'sync' => 'a synced device',
  'outside' => 'another app',
  _ => null,
};

// One page's hands, read as it opens and again each time it changes.
class Hands extends ValueNotifier<LastHands> {
  Hands(this._backend, this._path) : super(_unknown) {
    _changes.addListener(_read);
    // "today" and "yesterday" move at midnight.
    _clock.addListener(notifyListeners);
    unawaited(_read());
  }

  final Backend _backend;
  final String _path;
  late final _changes = PageChanges.of(_path);
  final _clock = DayClock();
  // The latest read asked for, as an older one may answer after it.
  var _asked = 0;
  var _disposed = false;

  String get today => _clock.day;

  Future<void> _read() async {
    final asked = ++_asked;
    var hands = _unknown;
    try {
      // Newest first; a row's actor wrote what replaced that version, at that time.
      final rows = await _backend.history(_path);
      DateTime? last(String actor) {
        final row = rows.where((row) => row.actor == actor).firstOrNull;
        return row == null ? null : DateTime.fromMillisecondsSinceEpoch(row.replacedAt * 1000);
      }

      final person = last('human');
      final name = person == null ? null : await signedInName(_backend);
      hands = (person: person, agent: last('agent'), name: name);
    } on Object catch (error) {
      // No line, rather than a stale one.
      debugPrint('Couldn’t read who last wrote: ${failureWords(error)}');
    }
    if (!_disposed && asked == _asked) value = hands;
  }

  @override
  void dispose() {
    _disposed = true;
    _changes.removeListener(_read);
    _clock.dispose();
    super.dispose();
  }
}

class HandsLine extends StatefulWidget {
  const HandsLine({super.key, required this.hands});

  final Hands hands;

  @override
  State<HandsLine> createState() => _HandsLineState();
}

class _HandsLineState extends State<HandsLine> {
  Hands get hands => widget.hands;

  @override
  void initState() {
    super.initState();
    hands.addListener(_changed);
  }

  @override
  void didUpdateWidget(HandsLine old) {
    super.didUpdateWidget(old);
    if (identical(old.hands, hands)) return;
    old.hands.removeListener(_changed);
    hands.addListener(_changed);
  }

  @override
  void dispose() {
    hands.removeListener(_changed);
    super.dispose();
  }

  // A second hand can wrap the line, maybe above the reader.
  void _changed() => keepPlace(context, context.findRenderObject() as RenderBox?);

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: hands,
    builder: (context, _) {
      final (:person, :agent, :name) = hands.value;
      final palette = Palette.of(context);
      final muted = TextStyle(fontSize: Font.ui, color: palette.muted);
      return Padding(
        padding: const EdgeInsets.only(bottom: Space.md),
        child: person == null && agent == null
            // Its room is held, so the page doesn't move when a hand appears.
            ? ExcludeSemantics(
                child: Visibility.maintain(
                  visible: false,
                  child: HandWords(
                    mark: const PersonMark(name: 'You', label: 'You'),
                    words: 'You',
                    style: muted,
                  ),
                ),
              )
            : Wrap(
                spacing: Space.lg,
                runSpacing: Space.xs,
                children: [
                  if (person != null)
                    HandWords(
                      mark: PersonMark(name: name ?? 'You', label: 'You'),
                      words: 'You, ${_when(context, person)}',
                      style: muted,
                    ),
                  if (agent != null)
                    HandWords(
                      mark: const AgentMark(),
                      words: 'Your agent, ${_when(context, agent)}',
                      style: palette.agentWords(Font.ui),
                    ),
                ],
              ),
      );
    },
  );

  String _when(BuildContext context, DateTime at) {
    final words = MaterialLocalizations.of(context);
    final day = todayDay(at);
    final date = day == hands.today
        ? 'today'
        : day == addDays(hands.today, -1)
        ? 'yesterday'
        : words.formatShortMonthDay(at);
    final time = words.formatTimeOfDay(
      TimeOfDay.fromDateTime(at),
      alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
    );
    return '$date $time';
  }
}

// Words about a hand behind its mark, sized to them; no mark where the hand isn't known.
class HandWords extends StatelessWidget {
  const HandWords({super.key, required this.mark, required this.words, required this.style});

  final Widget? mark;
  final String words;
  final TextStyle style;

  @override
  Widget build(BuildContext context) => MergeSemantics(
    child: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (mark case final mark?) ...[
          // The words beside it say whose it is.
          ExcludeSemantics(
            child: DefaultTextStyle.merge(
              style: TextStyle(fontSize: style.fontSize),
              child: mark,
            ),
          ),
          const SizedBox(width: Space.sm),
        ],
        Flexible(child: Text(words, style: style)),
      ],
    ),
  );
}
