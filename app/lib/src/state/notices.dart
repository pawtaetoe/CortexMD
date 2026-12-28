// Notices (toasts): what an action did, with Undo where it can be undone, and errors in
// words for the user. Each leaves on its own after a while, or when closed; errors stay until
// closed. A notice being read (pointer or focus on it) isn't taken away.
import 'dart:async';

import 'package:flutter/foundation.dart';

enum NoticeTone { info, error }

@immutable
class Notice {
  const Notice(
    this.id,
    this.words, {
    required this.tone,
    this.actionLabel,
    this.action,
    this.closeLabel,
    this.onClosed,
  });

  final int id;
  final String words;
  final NoticeTone tone;
  final String? actionLabel;
  final Future<void> Function()? action;
  // Words for closing it, such as Later, in place of the close icon.
  final String? closeLabel;
  // The reader closed it.
  final VoidCallback? onClosed;
}

// More than this at once and the oldest goes.
const _shownAtOnce = 3;

class Notices {
  final shown = ValueNotifier<List<Notice>>(const []);
  // How long each timed notice stays, and its running timer.
  final _stays = <int, Duration>{};
  final _timers = <int, Timer>{};
  // Those under the pointer or with the focus.
  final _held = <int>{};
  var _nextId = 0;

  // Shows `words`; an action (Undo, Open) gives the reader longer, or `stay` when given. One
  // with `closeLabel` stays until closed, as an error does.
  void say(
    String words, {
    NoticeTone tone = NoticeTone.info,
    String? actionLabel,
    Future<void> Function()? action,
    Duration? stay,
    String? closeLabel,
    VoidCallback? onClosed,
  }) {
    final notice = Notice(
      _nextId++,
      words,
      tone: tone,
      actionLabel: actionLabel,
      action: action,
      closeLabel: closeLabel,
      onClosed: onClosed,
    );
    final list = [...shown.value, notice];
    while (list.length > _shownAtOnce) {
      // Never one being read.
      final oldest = list.indexWhere((notice) => !_held.contains(notice.id));
      _forget(list.removeAt(oldest).id);
    }
    shown.value = list;
    final timed = switch ((tone, action)) {
      (NoticeTone.error, _) => null,
      _ when closeLabel != null => null,
      (_, null) => stay ?? const Duration(seconds: 5),
      _ => stay ?? const Duration(seconds: 8),
    };
    if (timed == null) return;
    _stays[notice.id] = timed;
    resume(notice.id);
  }

  void error(String words) => say(words, tone: NoticeTone.error);

  // Stops a notice's clock while it is hovered or focused.
  void pause(int id) {
    _held.add(id);
    _timers.remove(id)?.cancel();
  }

  // Starts a timed notice's full time again, once the pointer and focus have left it.
  void resume(int id) {
    _held.remove(id);
    final stay = _stays[id];
    if (stay == null) return;
    _timers.remove(id)?.cancel();
    _timers[id] = Timer(stay, () => dismiss(id));
  }

  void _forget(int id) {
    _held.remove(id);
    _stays.remove(id);
    _timers.remove(id)?.cancel();
  }

  void dismiss(int id) {
    _forget(id);
    final list = shown.value.where((notice) => notice.id != id).toList();
    if (list.length != shown.value.length) shown.value = list;
  }

  // The reader closed the notice.
  void close(Notice notice) {
    dismiss(notice.id);
    notice.onClosed?.call();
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
    _stays.clear();
  }
}
