// Resizes a pumped screen through every width, height and text size, as a finger's and as a
// mouse's, failing on any layout error.
import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const sweepWidths = <double>[
  320, 360, 390, 480, 600, 640, 720, 768, 834, 900, 1024, 1112, 1280, 1440, 1920, 2560, //
];
const _heights = <double>[360, 640, 900];
const _scales = <double>[1, 1.3, 1.6, 2];
const _platforms = [TargetPlatform.android, TargetPlatform.linux];

// `open` pumps the screen from nothing, once for each platform; `check` then looks for what
// must be on it at every size, named by `at` in a failure's reason. `leastDesktop` leaves out
// windows narrower than a computer lets the whole app get.
Future<void> sweep(
  WidgetTester tester, {
  required Future<void> Function() open,
  required Future<void> Function(String at) check,
  Iterable<double> widths = sweepWidths,
  double leastDesktop = 0,
}) async {
  FlutterErrorDetails? failed;
  final report = FlutterError.onError!;
  FlutterError.onError = (details) {
    failed ??= details;
    report(details);
  };
  try {
    for (final platform in _platforms) {
      debugDefaultTargetPlatformOverride = platform;
      await tester.pumpWidget(const SizedBox());
      tester.platformDispatcher.textScaleFactorTestValue = 1;
      await open();
      for (final scale in _scales) {
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        for (final height in _heights) {
          for (final width in widths) {
            if (platform == TargetPlatform.linux && width < leastDesktop) continue;
            tester.view.physicalSize = Size(width, height);
            await tester.pumpAndSettle();
            final at = '${platform.name} ${width.toInt()}x${height.toInt()} at ${scale}x';
            // The details name the widget that overflowed.
            expect(tester.takeException(), isNull, reason: failed == null ? at : '$at\n$failed');
            await check(at);
          }
        }
      }
    }
  } finally {
    FlutterError.onError = report;
    debugDefaultTargetPlatformOverride = null;
    tester.platformDispatcher.clearTextScaleFactorTestValue();
  }
}
