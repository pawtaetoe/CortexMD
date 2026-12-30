// The page picker's rows: each is a button the keyboard reaches with Tab and Enter presses,
// while the arrow keys still move the highlight from the search field and a click still picks.
// Enter while a search is out waits for its answer.
import 'dart:async';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/chosen_row.dart';
import 'package:cortexmd/src/ui/page/move_picker.dart';
import 'package:cortexmd/src/ui/page/page_picker.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _moved = 'Projects/Native app.md';
const _recipes = SearchHit(path: 'Recipes.md', title: 'Recipes', snippet: '');
const _reading = SearchHit(path: 'Reading list.md', title: 'Reading list', snippet: '');

// Holds back every search until told what it finds.
class _SlowSearch extends FakeBackend {
  final _waiting = <String, Completer<List<SearchHit>>>{};

  @override
  Future<List<SearchHit>> search(String query) => _waiting.putIfAbsent(query, Completer.new).future;

  void answer(String query, List<SearchHit> hits) => _waiting[query]!.complete(hits);

  void fail(String query) => _waiting[query]!.completeError(
    const BridgeError(code: 'IO', message: 'The search index can’t be read.'),
  );
}

// The picker for moving Native app, over a shell with its pages.
Future<FakeBackend> _openPicker(WidgetTester tester, {FakeBackend? backend}) async {
  final fake = await pumpShell(tester, backend: backend);
  unawaited(showMovePicker(tester.element(find.byType(Shell)), shellWorkspace(tester), _moved));
  await tester.pumpAndSettle();
  return fake;
}

// A page picker over searches that wait, and what it was closed with: null while it is open.
Future<(_SlowSearch, List<PickedPage?>)> _openSlow(WidgetTester tester) async {
  final backend = _SlowSearch();
  await pumpShell(tester, backend: backend);
  final closed = <PickedPage?>[];
  unawaited(
    showPagePicker(
      tester.element(find.byType(Shell)),
      shellWorkspace(tester),
      heading: 'Move to',
      action: 'Move inside',
      allowed: (_) => true,
      first: const PickedPage(null, 'Top level', ''),
    ).then(closed.add),
  );
  await tester.pumpAndSettle();
  return (backend, closed);
}

Future<void> _type(WidgetTester tester, String text) async {
  await tester.enterText(_search, text);
  await tester.pump();
}

Future<void> _press(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await tester.pumpAndSettle();
}

Finder get _search =>
    find.descendant(of: find.byType(PagePicker), matching: find.byType(TextField));

Finder _row(String title) => find.bySemanticsLabel('Move inside $title');

void main() {
  group('the arrows', () {
    // Thirty pages, more than the list shows at once.
    Future<Rect> openMany(WidgetTester tester) async {
      final backend = FakeBackend();
      backend.pages['local'] = {for (var at = 1; at <= 30; at++) 'Page $at.md': 'Page $at'};
      await pumpShell(tester, backend: backend);
      unawaited(
        showPagePicker(
          tester.element(find.byType(Shell)),
          shellWorkspace(tester),
          heading: 'Move to',
          action: 'Move inside',
          allowed: (path) => path.startsWith('Page '),
        ),
      );
      await tester.pumpAndSettle();
      return tester.getRect(
        find.descendant(of: find.byType(PagePicker), matching: find.byType(ListView)),
      );
    }

    void expectShown(WidgetTester tester, Rect list) {
      final chosen = tester.getRect(
        find.byWidgetPredicate((widget) => widget is ChosenBar && widget.chosen),
      );
      expect(chosen.top, greaterThanOrEqualTo(list.top));
      expect(chosen.bottom, lessThanOrEqualTo(list.bottom));
    }

    testWidgets('keep the row they move to in sight, round both ends', (tester) async {
      final list = await openMany(tester);
      for (var at = 0; at < 12; at++) {
        await _press(tester, LogicalKeyboardKey.arrowDown);
        expectShown(tester, list);
      }
      for (var at = 0; at < 13; at++) {
        await _press(tester, LogicalKeyboardKey.arrowUp);
        expectShown(tester, list);
      }
    });

    testWidgets('say the row they move to and its place', (tester) async {
      await openMany(tester);
      tester.takeAnnouncements();
      await _press(tester, LogicalKeyboardKey.arrowUp);
      await _press(tester, LogicalKeyboardKey.arrowDown);
      final said = [for (final each in tester.takeAnnouncements()) each.message];
      expect(said, [endsWith(', 30 of 30'), endsWith(', 1 of 30')]);
      expect(said.first, startsWith('Page '));
    });
  });

  group('Enter while a search is out', () {
    testWidgets('picks nothing until the answer comes, then its first page', (tester) async {
      final (backend, closed) = await _openSlow(tester);
      await _type(tester, 'Recipes');
      await _press(tester, LogicalKeyboardKey.enter);
      expect(closed, isEmpty);

      backend.answer('Recipes', [_recipes, _reading]);
      await tester.pumpAndSettle();
      expect(closed.single?.path, 'Recipes.md');
    });

    testWidgets('is forgotten once more is typed', (tester) async {
      final (backend, closed) = await _openSlow(tester);
      await _type(tester, 'Re');
      await _press(tester, LogicalKeyboardKey.enter);
      await _type(tester, 'Rec');
      backend.answer('Re', [_reading]);
      backend.answer('Rec', [_recipes]);
      await tester.pumpAndSettle();
      expect(closed, isEmpty);
      expect(_row('Recipes'), findsOneWidget);
    });

    testWidgets('picks nothing when no page is found', (tester) async {
      final (backend, closed) = await _openSlow(tester);
      await _type(tester, 'zebra');
      await _press(tester, LogicalKeyboardKey.enter);
      backend.answer('zebra', []);
      await tester.pumpAndSettle();
      expect(closed, isEmpty);
      expect(find.text('No pages match.'), findsOneWidget);
    });

    testWidgets('picks nothing when the search fails, and says why', (tester) async {
      final (backend, closed) = await _openSlow(tester);
      await _type(tester, 'Recipes');
      await _press(tester, LogicalKeyboardKey.enter);
      backend.fail('Recipes');
      await tester.pumpAndSettle();
      expect(closed, isEmpty);
      expect(find.textContaining('Search failed.'), findsOneWidget);
    });

    testWidgets('closes nothing else when the answer comes after Escape', (tester) async {
      final (backend, closed) = await _openSlow(tester);
      await _type(tester, 'Recipes');
      await _press(tester, LogicalKeyboardKey.enter);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pump(const Duration(milliseconds: 20));
      // Still fading out.
      expect(find.byType(PagePicker), findsOneWidget);
      backend.answer('Recipes', [_recipes]);
      await tester.pumpAndSettle();
      expect(closed, [null]);
      expect(find.byType(Shell), findsOneWidget);
    });
  });

  group('a row the arrows chose while a search is out', () {
    testWidgets('stays chosen where the answer puts it', (tester) async {
      final (backend, closed) = await _openSlow(tester);
      await _type(tester, 'Re');
      backend.answer('Re', [_recipes, _reading]);
      await tester.pumpAndSettle();
      await _type(tester, 'R');
      await _press(tester, LogicalKeyboardKey.arrowDown);
      backend.answer('R', [
        const SearchHit(path: 'Journal.md', title: 'Journal', snippet: ''),
        _recipes,
        _reading,
      ]);
      await tester.pumpAndSettle();
      expect(tester.getSemantics(_row('Reading list')), isSemantics(isSelected: true));
      await _press(tester, LogicalKeyboardKey.enter);
      expect(closed.single?.path, 'Reading list.md');
    });

    testWidgets('leaves none chosen when the answer hasn’t got it', (tester) async {
      final (backend, closed) = await _openSlow(tester);
      await _type(tester, 'Re');
      backend.answer('Re', [_recipes, _reading]);
      await tester.pumpAndSettle();
      await _type(tester, 'Rec');
      await _press(tester, LogicalKeyboardKey.arrowDown);
      await _press(tester, LogicalKeyboardKey.enter);
      backend.answer('Rec', [_recipes]);
      await tester.pumpAndSettle();
      expect(closed, isEmpty);
      expect(tester.getSemantics(_row('Recipes')), isNot(isSemantics(isSelected: true)));

      await _press(tester, LogicalKeyboardKey.arrowUp);
      await _press(tester, LogicalKeyboardKey.enter);
      expect(closed.single?.path, 'Recipes.md');
    });
  });

  testWidgets('a row is as tall as its two lines at a large text size', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await _openPicker(tester);
    final row = tester.getRect(_row('Editor spike'));
    for (final words in ['Editor spike', 'Projects']) {
      final line = tester.getRect(
        find.descendant(of: find.byType(PagePicker), matching: find.text(words)).last,
      );
      expect(line.top, greaterThanOrEqualTo(row.top));
      expect(line.bottom, lessThanOrEqualTo(row.bottom));
    }
  });

  testWidgets('Tab from Close goes straight to the search field', (tester) async {
    await _openPicker(tester);
    final close = find.descendant(
      of: find.byType(PagePicker),
      matching: find.byIcon(AppIcons.close),
    );
    Focus.of(tester.element(close)).requestFocus();
    await tester.pump();
    await _press(tester, LogicalKeyboardKey.tab);
    final state = tester.state<EditableTextState>(
      find.descendant(of: _search, matching: find.byType(EditableText)),
    );
    expect(state.widget.focusNode.hasPrimaryFocus, isTrue);
  });

  testWidgets('Tab from the search field reaches a row and Enter picks it', (tester) async {
    final backend = await _openPicker(tester);
    expect(_row('Top level'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    // The first row is Top level, so the page left Projects.
    expect(backend.pages['local']!['Native app.md'], 'Native app');
    expect(backend.pages['local']!.containsKey(_moved), isFalse);
  });

  testWidgets('the arrow keys move the highlight from the field, and Enter picks that row', (
    tester,
  ) async {
    final backend = await _openPicker(tester);
    expect(tester.getSemantics(_row('Top level')), isSemantics(isSelected: true));

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pump();
    expect(tester.getSemantics(_row('Top level')), isNot(isSemantics(isSelected: true)));

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await tester.pump();
    expect(tester.getSemantics(_row('Top level')), isSemantics(isSelected: true));
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(backend.pages['local']!['Native app.md'], 'Native app');
  });

  testWidgets('a click on a row picks it', (tester) async {
    final backend = await _openPicker(tester);
    await tester.tap(find.text('Top level'));
    await tester.pumpAndSettle();
    expect(backend.pages['local']!['Native app.md'], 'Native app');
  });
}
