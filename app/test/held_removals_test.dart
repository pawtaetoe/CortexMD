// The question before pages leave this device because the server no longer has them, over fakes.
import 'dart:convert';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/state/held_removals.dart';
import 'package:cortexmd/src/ui/held_layer.dart';
import 'package:cortexmd/src/ui/held_list.dart';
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
  // Made up from the counts when not given.
  List<HeldFile>? list,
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
      'list': [
        for (final file
            in list ??
                [
                  for (var at = 0; at < pages; at++) (path: '$side:Lost $at.md', older: false),
                  for (var at = 0; at < files; at++) (path: '$side:file $at.png', older: false),
                  for (var at = 0; at < older; at++) (path: '$side:Old $at.md', older: true),
                ])
          {'path': file.path, 'older': file.older},
      ],
    }),
  ),
);

ScrollPosition _listed(WidgetTester tester) => tester
    .state<ScrollableState>(
      find.descendant(of: find.byType(HeldList), matching: find.byType(Scrollable)),
    )
    .position;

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
    // 14 wait by now, so the answer about 12 goes nowhere.
    expect(backend.removalAnswers, isEmpty);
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
    expect(backend.removalAnswers.map((answer) => answer.count), unorderedEquals([14, 2]));
    expect(find.byType(PanelCard), findsNothing);
  });

  testWidgets('it names each page as the sidebar does, else by its file', (tester) async {
    final backend = FakeBackend(paired: true);
    backend.pages['server'] = {'server:q3-plan.md': 'Plan for autumn'};
    await pumpShell(tester, backend: backend);
    _tell(
      backend,
      pages: 1,
      files: 1,
      older: 1,
      list: [
        (path: 'server:q3-plan.md', older: true),
        (path: 'server:Trips/Lisbon.md', older: false),
        (path: 'server:Trips/map.png', older: false),
      ],
    );
    await tester.pumpAndSettle();
    Finder named(String name) =>
        find.descendant(of: find.byType(HeldList), matching: find.text(name));
    for (final name in ['Plan for autumn', 'Lisbon', 'map.png']) {
      expect(named(name), findsOneWidget);
    }
    expect(named('Older version on the server'), findsOneWidget);
  });

  testWidgets('the same pages told again are not asked about again, others are', (tester) async {
    final backend = await _asked(tester, pages: 1);
    await _tap(tester, 'Keep my pages');
    _tell(backend, pages: 1);
    await tester.pumpAndSettle();
    expect(find.byType(PanelCard), findsNothing);

    _tell(backend, pages: 1, list: [(path: 'server:Other.md', older: false)]);
    await tester.pumpAndSettle();
    expect(find.text('Other'), findsOneWidget);
  });

  testWidgets('an answer about pages that no longer wait is not sent for as many others', (
    tester,
  ) async {
    final backend = await _asked(tester, pages: 1);
    _tell(backend, pages: 1, list: [(path: 'server:Other.md', older: false)]);
    await tester.pumpAndSettle();
    await _tap(tester, 'Remove them');
    expect(backend.removalAnswers, isEmpty);
    expect(find.text('Other'), findsOneWidget);
    await _tap(tester, 'Remove them');
    expect(backend.removalAnswers, [(side: 'server', count: 1, keep: false)]);
  });

  testWidgets('a long list scrolls from the keyboard, with the buttons in reach', (tester) async {
    await _asked(tester, pages: 1200);
    expect(find.text('Keep my pages').hitTestable(), findsOneWidget);
    expect(_listed(tester).pixels, 0);
    // Not now has the focus; the list comes before it.
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.pageDown);
    await tester.pumpAndSettle();
    expect(_listed(tester).pixels, greaterThan(0));
    await tester.sendKeyEvent(LogicalKeyboardKey.end);
    await tester.pumpAndSettle();
    expect(find.text('Lost 1199'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.home);
    await tester.pumpAndSettle();
    expect(_listed(tester).pixels, 0);
  });

  testWidgets('Tab passes by a list that fits', (tester) async {
    await _asked(tester, pages: 1);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    // Round to the last button.
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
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
