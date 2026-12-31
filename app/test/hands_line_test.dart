// The hands line under a page's title: who last wrote, from local history.
import 'dart:convert';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/ui/kit/hands.dart';
import 'package:cortexmd/src/ui/page/hands_line.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _journal = 'Journal.md';

// A version replaced by `actor`, at `hour`:00 `daysAgo` days back.
PageVersion _row(String actor, int daysAgo, int hour) {
  final now = DateTime.now();
  final at = DateTime(now.year, now.month, now.day - daysAgo, hour);
  return PageVersion(
    hash: '$actor$daysAgo$hour',
    replacedAt: at.millisecondsSinceEpoch ~/ 1000,
    actor: actor,
  );
}

Future<void> _openJournal(WidgetTester tester, FakeBackend backend) async {
  await pumpShell(tester, backend: backend);
  await tester.tap(find.descendant(of: find.byType(RowBody), matching: find.text('Journal')));
  await tester.pumpAndSettle();
}

// The line's words, in order.
List<String> _words(WidgetTester tester) => [
  for (final text in tester.widgetList<Text>(
    find.descendant(of: find.byType(HandsLine), matching: find.textContaining(', ')),
  ))
    text.data!,
];

Finder _titleField() => find.byWidgetPredicate(
  (widget) => widget is EditableText && widget.focusNode.debugLabel == 'title',
);

void main() {
  testWidgets('the newest row of each hand shows', (tester) async {
    final backend = FakeBackend()
      ..versions[_journal] = [
        _row('agent', 0, 9),
        _row('human', 1, 18),
        _row('human', 2, 11),
        _row('agent', 3, 8),
      ];
    await _openJournal(tester, backend);

    expect(_words(tester), ['You, yesterday 6:00 PM', 'Your agent, today 9:00 AM']);
    expect(find.byType(PersonMark), findsOneWidget);
    expect(find.byType(AgentMark), findsOneWidget);
    expect(find.bySemanticsLabel('You, yesterday 6:00 PM'), findsOneWidget);
    expect(find.bySemanticsLabel('Your agent, today 9:00 AM'), findsOneWidget);
  });

  testWidgets('with no agent row only the person shows, an older day by date', (tester) async {
    final row = _row('human', 5, 7);
    final backend = FakeBackend()..versions[_journal] = [row];
    await _openJournal(tester, backend);

    final context = tester.element(find.byType(HandsLine));
    final date = MaterialLocalizations.of(context)
        .formatShortMonthDay(DateTime.fromMillisecondsSinceEpoch(row.replacedAt * 1000));
    expect(_words(tester), ['You, $date 7:00 AM']);
    expect(find.byType(AgentMark), findsNothing);
  });

  testWidgets('synced and outside writes are neither hand', (tester) async {
    final backend = FakeBackend()..versions[_journal] = [_row('sync', 0, 9), _row('outside', 0, 8)];
    await _openJournal(tester, backend);

    expect(_words(tester), isEmpty);
    expect(find.bySemanticsLabel(RegExp('^You')), findsNothing);
  });

  testWidgets('a hand arriving moves nothing below it', (tester) async {
    final backend = FakeBackend();
    await _openJournal(tester, backend);
    final held = tester.getRect(find.byType(HandsLine));
    expect(held.height, greaterThan(0));
    expect(find.bySemanticsLabel(RegExp('^You')), findsNothing);

    backend.versions[_journal] = [_row('human', 0, 9)];
    backend.eventSink.add(AppEvent(name: 'vault-changed', payload: jsonEncode([_journal])));
    await tester.pumpAndSettle();

    expect(_words(tester), ['You, today 9:00 AM']);
    expect(tester.getRect(find.byType(HandsLine)), held);
  });

  testWidgets('a history that can’t be read leaves the page working', (tester) async {
    final backend = FakeBackend()
      ..versions[_journal] = [_row('human', 0, 9)]
      ..readFailures['history'] = const BridgeError(code: 'IO', message: 'Disk error.');
    await _openJournal(tester, backend);

    expect(_words(tester), isEmpty);
    await tester.enterText(_titleField(), 'Diary');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(backend.savedFrontmatter.last, contains('"title":"Diary"'));
    expect(tester.takeException(), isNull);
  });

  testWidgets('the line is read again after a save and after an agent’s write', (tester) async {
    final backend = FakeBackend();
    await _openJournal(tester, backend);

    backend.versions[_journal] = [_row('human', 0, 9)];
    await tester.enterText(_titleField(), 'Diary');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(_words(tester), ['You, today 9:00 AM']);

    backend.versions[_journal] = [_row('agent', 0, 10), _row('human', 0, 9)];
    backend.eventSink.add(AppEvent(name: 'vault-changed', payload: jsonEncode([_journal])));
    await tester.pumpAndSettle();
    expect(_words(tester), ['You, today 9:00 AM', 'Your agent, today 10:00 AM']);
  });
}
