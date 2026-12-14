// Times an interaction from its action to the end of raster of the first frame showing
// its change, on the engine's clock (FrameTiming), as the 8c editor spike measured. The
// action runs at the start of a frame, so the wait for vsync before it is not counted.
import 'dart:async';
import 'dart:developer';
import 'dart:math';
import 'dart:ui' as ui;

import 'package:flutter/scheduler.dart';

class FrameTimer {
  FrameTimer() {
    SchedulerBinding.instance.addTimingsCallback(_frames.addAll);
  }

  final _frames = <ui.FrameTiming>[];
  final _marks = <String, List<({int start, int shown})>>{};
  final _windows = <String, List<({int start, int end})>>{};

  // Runs `run`, then waits `settle` for the motion it starts; the sample is the window's
  // slowest frame, build start to raster end.
  Future<void> worst(
    String label,
    Future<void> Function() run, {
    Duration settle = const Duration(milliseconds: 600),
  }) async {
    final start = Timeline.now;
    await run();
    await Future<void>.delayed(settle);
    _windows.putIfAbsent(label, () => []).add((start: start, end: Timeline.now));
  }

  // Runs `action`, then waits for a frame after which `shown` holds.
  Future<void> time(String label, void Function() action, bool Function() shown) async {
    final done = Completer<({int start, int shown})>();
    late final int start;
    void check(Duration _) {
      if (shown()) {
        done.complete((start: start, shown: Timeline.now));
      } else {
        SchedulerBinding.instance.addPostFrameCallback(check);
      }
    }

    SchedulerBinding.instance.scheduleFrameCallback((_) {
      start = Timeline.now;
      action();
      SchedulerBinding.instance.addPostFrameCallback(check);
    });
    SchedulerBinding.instance.scheduleFrame();
    final mark = await done.future.timeout(const Duration(seconds: 20));
    _marks.putIfAbsent(label, () => []).add(mark);
  }

  // Each label's samples in milliseconds, once the engine has reported the frames.
  Future<Map<String, List<double>>> collect() async {
    await Future<void>.delayed(const Duration(milliseconds: 1500));
    _frames.sort(
      (a, b) => a
          .timestampInMicroseconds(ui.FramePhase.buildStart)
          .compareTo(b.timestampInMicroseconds(ui.FramePhase.buildStart)),
    );
    int at(ui.FrameTiming frame, ui.FramePhase phase) => frame.timestampInMicroseconds(phase);
    final samples = <String, List<double>>{};
    for (final MapEntry(key: label, value: marks) in _marks.entries) {
      for (final mark in marks) {
        // The mark is taken after the frame's build (in its post-frame callbacks), which
        // the engine may stamp a little later than buildFinish: the last frame begun.
        final frame = _frames
            .where((frame) => at(frame, ui.FramePhase.buildStart) <= mark.shown)
            .lastOrNull;
        if (frame == null) {
          throw StateError('No frame timing for a $label sample.');
        }
        final micros = at(frame, ui.FramePhase.rasterFinish) - mark.start;
        samples.putIfAbsent(label, () => []).add(micros / 1000);
      }
    }
    for (final MapEntry(key: label, value: windows) in _windows.entries) {
      for (final window in windows) {
        final spans = [
          for (final frame in _frames)
            if (at(frame, ui.FramePhase.buildStart) >= window.start &&
                at(frame, ui.FramePhase.buildStart) <= window.end)
              at(frame, ui.FramePhase.rasterFinish) - at(frame, ui.FramePhase.buildStart),
        ];
        if (spans.isEmpty) throw StateError('No frame timing for a $label sample.');
        samples.putIfAbsent(label, () => []).add(spans.reduce(max) / 1000);
      }
    }
    return samples;
  }
}

double percentile(List<double> samples, double share) {
  final sorted = [...samples]..sort();
  final at = (share * sorted.length).ceil() - 1;
  return sorted[at.clamp(0, sorted.length - 1)];
}
