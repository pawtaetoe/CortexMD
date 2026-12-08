// Notices (toasts): what an action did, with Undo where it can be undone, and errors in
// words for the user. Each leaves on its own after a while, or when closed.
import 'dart:async';

import 'package:flutter/foundation.dart';

enum NoticeTone { info, error }

@immutable
class Notice {
  const Notice(this.id, this.words, {required this.tone, this.actionLabel, this.action});

  final int id;
  final String words;
  final NoticeTone tone;
  final String? actionLabel;
  final Future<void> Function()? action;
}

// More than this at once and the oldest goes.
const _shownAtOnce = 3;

class Notices {
  final shown = ValueNotifier<List<Notice>>(const []);
  final _timers = <int, Timer>{};
  var _nextId = 0;

  // Shows `words`; an action (Undo, Open) gives the reader longer.
  void say(
    String words, {
    NoticeTone tone = NoticeTone.info,
    String? actionLabel,
    Future<void> Function()? action,
  }) {
    final notice = Notice(_nextId++, words, tone: tone, actionLabel: actionLabel, action: action);
    final list = [...shown.value, notice];
    while (list.length > _shownAtOnce) {
      _timers.remove(list.removeAt(0).id)?.cancel();
    }
    shown.value = list;
    final stay = switch ((tone, action)) {
      (NoticeTone.error, _) => const Duration(seconds: 10),
      (_, null) => const Duration(seconds: 5),
      _ => const Duration(seconds: 8),
    };
    _timers[notice.id] = Timer(stay, () => dismiss(notice.id));
  }

  void error(String words) => say(words, tone: NoticeTone.error);

  void dismiss(int id) {
    _timers.remove(id)?.cancel();
    final list = shown.value.where((notice) => notice.id != id).toList();
    if (list.length != shown.value.length) shown.value = list;
  }

  // Runs the notice's action once, then takes the notice away.
  Future<void> act(Notice notice) async {
    dismiss(notice.id);
    await notice.action?.call();
  }

  void dispose() {
    for (final timer in _timers.values) {
      timer.cancel();
    }
    _timers.clear();
  }
}
