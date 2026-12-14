// A real click on the property bar's status chip (tool/input-probe.sh with
// INPUT_PROBE_TARGET=status_tap_probe_test.dart): the window at 1440×900 on the probe's
// private X display, xdotool clicks the chip's middle and near each of its edges, and each
// click must open the status menu. Prints an INPUT_STATUS_TAP line per click.
// Skips unless INPUT_PROBE=1 and DISPLAY is INPUT_PROBE_DISPLAY, so it never clicks on
// another display.
import 'dart:io';

import 'package:cortexmd/src/ui/page/property_fields.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import 'support/real_app.dart';

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  // The window's own clicks reach the app, as they do outside a test.
  binding.shouldPropagateDevicePointerEvents = true;
  final env = Platform.environment;
  final display = env['INPUT_PROBE_DISPLAY'];
  final probing = env['INPUT_PROBE'] == '1' && display != null && env['DISPLAY'] == display;

  // Runs xdotool on the probe's display only, pumping frames meanwhile; what it printed.
  Future<String> xdotool(WidgetTester tester, List<String> args) async {
    final run = Process.run('xdotool', args, environment: {'DISPLAY': display!});
    var done = false;
    final result = run.whenComplete(() => done = true);
    while (!done) {
      await tester.pump(const Duration(milliseconds: 16));
    }
    final ran = await result;
    if (ran.exitCode != 0) throw StateError('xdotool ${args.join(' ')}: ${ran.stderr}');
    return (ran.stdout as String).trim();
  }

  Future<void> settle(WidgetTester tester, Duration time) async {
    final end = DateTime.now().add(time);
    while (DateTime.now().isBefore(end)) {
      await tester.pump(const Duration(milliseconds: 16));
    }
  }

  testWidgets('a real click on the status chip opens its menu', (tester) async {
    final home = throwawayHome();
    File('${home.path}/CortexMD/Plan.md').writeAsStringSync(
      '---\nstatus: review\ntags: [writing, weekly]\ndate: 2026-12-09\n---\n\nThe plan.\n',
    );
    final workspace = await startRealApp(tester, home);
    final window = (await xdotool(tester, [
      'search',
      '--sync',
      '--onlyvisible',
      '--class',
      appWindowClass,
    ])).split('\n').first;
    await xdotool(tester, ['windowsize', '--sync', window, '1440', '900']);
    await xdotool(tester, ['windowfocus', '--sync', window]);
    await settle(tester, const Duration(seconds: 1));
    final view = tester.view;
    final ratio = view.devicePixelRatio;
    final size = view.physicalSize;
    // ignore: avoid_print
    print('INPUT_STATUS_TAP window ${size.width.round()}×${size.height.round()} ratio $ratio');

    await workspace.openPage('Plan.md', 'Plan');
    await settle(tester, const Duration(milliseconds: 800));
    final chip = tester.getRect(find.byType(StatusChip));
    final menuOpen = find.text('Archived');
    final spots = {
      'middle': chip.center,
      'left edge': Offset(chip.left + 2, chip.center.dy),
      'right edge': Offset(chip.right - 2, chip.center.dy),
      'top edge': Offset(chip.center.dx, chip.top + 1),
      'bottom edge': Offset(chip.center.dx, chip.bottom - 1),
    };
    final missed = <String>[];
    for (final MapEntry(key: name, value: spot) in spots.entries) {
      await xdotool(tester, [
        'mousemove',
        '--window',
        window,
        '--sync',
        '${(spot.dx * ratio).round()}',
        '${(spot.dy * ratio).round()}',
      ]);
      await settle(tester, const Duration(milliseconds: 200));
      await xdotool(tester, ['click', '1']);
      await settle(tester, const Duration(milliseconds: 500));
      final opened = menuOpen.evaluate().isNotEmpty;
      final at = '${spot.dx.round()},${spot.dy.round()}';
      final box =
          '${chip.left.round()},${chip.top.round()} ${chip.width.round()}×${chip.height.round()}';
      // ignore: avoid_print
      print('INPUT_STATUS_TAP ${opened ? 'ok' : 'MISSED'} $name at $at in chip $box');
      if (!opened) missed.add(name);
      if (opened) {
        await xdotool(tester, ['key', 'Escape']);
        await settle(tester, const Duration(milliseconds: 400));
      }
    }
    expect(missed, isEmpty, reason: 'clicks that opened no status menu');
  }, skip: !probing);
}
