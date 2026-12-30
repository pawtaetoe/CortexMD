// The hands line under a page's title (docs/design.md, Signature): when a person and an agent
// last wrote. From local history, so 30 days and this device only; synced and outside writes
// are neither hand.
import 'dart:async';

import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../core/backend.dart';
import '../../editor/page_changes.dart';
import '../../state/day_clock.dart';
import '../kit/hands.dart';
import '../kit/tokens.dart';

// When each hand last wrote; null where history doesn't say. `name` is the person's account.
typedef LastHands = ({DateTime? person, DateTime? agent, String? name});

const LastHands _unknown = (person: null, agent: null, name: null);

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
      hands = (person: person, agent: last('agent'), name: person == null ? null : await _name());
    } on Object catch (error) {
      // No line, rather than a stale one.
      debugPrint('Couldn’t read who last wrote: ${failureWords(error)}');
    }
    if (!_disposed && asked == _asked) value = hands;
  }

  Future<String?> _name() async {
    try {
      return await _backend.signedInUser();
    } on Object {
      return null;
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _changes.removeListener(_read);
    _clock.dispose();
    super.dispose();
  }
}

class HandsLine extends StatelessWidget {
  const HandsLine({super.key, required this.hands});

  final Hands hands;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: hands,
    builder: (context, _) {
      final (:person, :agent, :name) = hands.value;
      if (person == null && agent == null) return const SizedBox.shrink();
      final palette = Palette.of(context);
      return Padding(
        padding: const EdgeInsets.only(bottom: Space.md),
        child: Wrap(
          spacing: Space.lg,
          runSpacing: Space.xs,
          children: [
            if (person != null)
              _Entry(
                mark: PersonMark(name: name ?? 'You', label: 'You'),
                words: 'You, ${_when(context, person)}',
                style: TextStyle(fontSize: Font.ui, color: palette.muted),
              ),
            if (agent != null)
              _Entry(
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

class _Entry extends StatelessWidget {
  const _Entry({required this.mark, required this.words, required this.style});

  final Widget mark;
  final String words;
  final TextStyle style;

  @override
  Widget build(BuildContext context) => MergeSemantics(
    child: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        // The words beside it say whose it is.
        ExcludeSemantics(
          child: DefaultTextStyle.merge(
            style: const TextStyle(fontSize: Font.ui),
            child: mark,
          ),
        ),
        const SizedBox(width: Space.sm),
        Flexible(child: Text(words, style: style)),
      ],
    ),
  );
}
