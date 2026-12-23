// Tells when the device's day changes while the app stays open: a timer to the next local
// midnight, and a check when the app comes back to the front.
import 'dart:async';

import 'package:flutter/foundation.dart';

import '../calendar/calendar_dates.dart';

class DayClock extends ChangeNotifier {
  DayClock({DateTime Function()? now}) : _now = now ?? DateTime.now {
    _day = todayDay(_now());
    _schedule();
  }

  final DateTime Function() _now;
  late String _day;
  Timer? _timer;

  String get day => _day;

  // Reads the day again; listeners hear only a change.
  void check() {
    final next = todayDay(_now());
    _schedule();
    if (next == _day) return;
    _day = next;
    notifyListeners();
  }

  void _schedule() {
    _timer?.cancel();
    final now = _now();
    // A second past midnight, so a timer that fires early still lands on the new day.
    final midnight = DateTime(now.year, now.month, now.day + 1, 0, 0, 1);
    _timer = Timer(midnight.difference(now), check);
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }
}
