// The question before pages leave this device because the server no longer has them, over fakes.
import 'dart:convert';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/ui/held_layer.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _phone = Size(390, 844);
const _title = 'Keep 12 pages?';
const _summary = '12 pages in “Synced” are no longer on the server.';

void _tell(
  FakeBackend backend, {
  String side = 'server',
  String? name,
  int pages = 0,
  int files = 0,
  int older = 0,
  bool gone = false,
}) => backend.eventSink.add(
  AppEvent(
    name: 'held-removals',
    payload: jsonEncode({
      'side': side,
      'name': name,
      'pages': pages,
      'files': files,
      'older': older,
      'gone': gone,
    }),
  ),
);

Future<FakeBackend> _asked(
  WidgetTester tester, {
  int pages = 12,
  int files = 0,
  int older = 0,
}) async {
  final backend = await pumpShell(tester, backend: FakeBackend(paired: true));
  _tell(backend, pages: pages, files: files, older: older);
  await tester.pumpAndSettle();
  return backend;
}

Future<void> _tap(WidgetTester tester, String label) async {
  await tester.ensureVisible(find.text(label));
  await tester.tap(find.text(label));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('pages the server lost are asked about, and Keep answers for them', (tester) async {
    final backend = await _asked(tester);
    expect(find.text(_title), findsOneWidget);
    expect(
      find.text(
        '$_summary They may have been deleted on another device, or the server was restored or '
        'set up again.\n\n'
        'If you keep them, they go back on the server. If you remove them, they are deleted from '
        'this device.\n\n'
        'Nothing changes until you choose.',
      ),
      findsOneWidget,
    );
    await _tap(tester, 'Keep my pages');
    expect(backend.removalAnswers, [(side: 'server', count: 12, keep: true)]);

    _tell(backend);
    await tester.pumpAndSettle();
    expect(find.text(_summary), findsNothing);
  });

  testWidgets('Remove them answers so', (tester) async {
    final backend = await _asked(tester, pages: 1, files: 2);
    expect(find.text('Keep 1 page and 2 files?'), findsOneWidget);
    await _tap(tester, 'Remove them');
    expect(backend.removalAnswers, [(side: 'server', count: 3, keep: false)]);
  });

  testWidgets('older versions on the server are named, and its versions offered', (tester) async {
    final backend = await _asked(tester, pages: 0, older: 1);
    expect(find.text(_title.replaceFirst('12 pages', '1 page')), findsOneWidget);
    expect(
      find.textContaining('The server has an older version of 1 page in “Synced”.'),
      findsWidgets,
    );
    await _tap(tester, 'Use the server’s');
    expect(backend.removalAnswers.single.keep, isFalse);
  });

  testWidgets('put off, it answers nothing and a notice asks again', (tester) async {
    final backend = await _asked(tester);
    // Not now has the focus, so a key typed as the question came changes nothing.
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(find.text(_title), findsNothing);
    expect(backend.removalAnswers, isEmpty);

    // More of the same only changes the notice.
    _tell(backend, pages: 13);
    await tester.pumpAndSettle();
    expect(find.byType(PanelCard), findsNothing);
    expect(find.text(_summary.replaceFirst('12', '13')), findsOneWidget);

    await _tap(tester, 'Decide…');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(backend.removalAnswers, isEmpty);
    await _tap(tester, 'Decide…');
    await _tap(tester, 'Remove them');
    expect(backend.removalAnswers, [(side: 'server', count: 13, keep: false)]);
  });

  testWidgets('sides are asked about in turn, and a changed one again', (tester) async {
    final backend = await _asked(tester);
    _tell(backend, side: 'space:team', name: 'Team', pages: 2, gone: true);
    _tell(backend, pages: 14);
    await tester.pumpAndSettle();
    await _tap(tester, 'Keep my pages');
    expect(backend.removalAnswers.single.count, 12);

    // App-core changed nothing for 12, as 14 wait by now.
    final asked = <String>[];
    for (var turn = 0; turn < 2; turn++) {
      final team = find.text('Keep the pages of “Team”?').evaluate().isNotEmpty;
      asked.add(team ? 'team' : 'server');
      if (team) {
        expect(
          find.textContaining('If you keep them, they are copied to your Synced pages.'),
          findsOneWidget,
        );
      }
      await _tap(tester, 'Keep my pages');
    }
    expect(asked, unorderedEquals(['team', 'server']));
    expect(backend.removalAnswers.map((answer) => answer.count), unorderedEquals([12, 14, 2]));
    expect(find.byType(PanelCard), findsNothing);
  });

  for (final guest in [false, true]) {
    testWidgets('a lost space says where its copies go to ${guest ? 'a guest' : 'a user'}', (
      tester,
    ) async {
      final backend = FakeBackend(paired: true)..guest = guest;
      await pumpShell(tester, backend: backend);
      _tell(backend, side: 'space:team', name: 'Team', pages: 2, gone: true);
      await tester.pumpAndSettle();
      final folder = guest ? 'a separate folder on this device' : 'your Synced pages';
      expect(
        find.text(
          '“Team” is no longer on the server. This device still has 2 pages of it. You may no '
          'longer have access, or the server was restored or set up again.\n\n'
          'If you keep them, they are copied to $folder. If you remove them, only edits that '
          'didn’t sync are copied there. The rest is deleted from this device.\n\n'
          'Nothing changes until you choose.',
        ),
        findsOneWidget,
      );
    });
  }

  testWidgets('it still waits after another vault opens', (tester) async {
    final backend = await _asked(tester);
    await _tap(tester, 'Not now');
    final before = shellWorkspace(tester);
    await before.switchVault(backend.reopenVault);
    await tester.pumpAndSettle();
    expect(identical(shellWorkspace(tester), before), isFalse);
    expect(find.text(_summary), findsOneWidget);
  });

  for (final brightness in Brightness.values) {
    for (final scale in [1.0, 3.0]) {
      testWidgets(
        'on a ${brightness.name} phone at ${(scale * 100).toInt()}% text nothing is cut',
        (tester) async {
          tester.platformDispatcher
            ..platformBrightnessTestValue = brightness
            ..textScaleFactorTestValue = scale;
          addTearDown(tester.platformDispatcher.clearAllTestValues);
          final backend = await pumpShell(tester, backend: FakeBackend(paired: true), size: _phone);
          _tell(backend, pages: 1200, files: 30, older: 4);
          await tester.pumpAndSettle();
          void allFit(Finder within) {
            final all = find.descendant(of: within, matching: find.byType(Text));
            expect(all, findsWidgets);
            for (final words in all.evaluate()) {
              final box = words.renderObject! as RenderBox;
              final left = box.localToGlobal(Offset.zero).dx;
              expect(left, greaterThanOrEqualTo(0));
              expect(left + box.size.width, lessThanOrEqualTo(_phone.width));
            }
          }

          allFit(find.byType(PanelCard));
          await _tap(tester, 'Not now');
          expect(tester.takeException(), isNull);
          allFit(find.byType(HeldNotices));
          await _tap(tester, 'Decide…');
          await _tap(tester, 'Use the server’s');
          expect(backend.removalAnswers, [(side: 'server', count: 1234, keep: false)]);
        },
        variant: TargetPlatformVariant.only(TargetPlatform.android),
      );
    }
  }
}
