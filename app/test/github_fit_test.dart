// GitHub's views in every window and at large text: no layout errors, the actions and the
// repository's name in the window, titles that can be read, and lists that a swipe or a wheel
// brings into reach from under the header.
import 'dart:io';
import 'dart:math' as math;

import 'package:cortexmd/src/rust/api/github.dart';
import 'package:cortexmd/src/rust/api/github_live.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/github/branches_view.dart';
import 'package:cortexmd/src/ui/github/diff_view.dart';
import 'package:cortexmd/src/ui/github/issue_detail.dart';
import 'package:cortexmd/src/ui/github/issue_parts.dart';
import 'package:cortexmd/src/ui/github/issues_view.dart';
import 'package:cortexmd/src/ui/github/pull_detail.dart';
import 'package:cortexmd/src/ui/github/pull_parts.dart';
import 'package:cortexmd/src/ui/github/runs_view.dart';
import 'package:cortexmd/src/ui/github/section_parts.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/layout.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/sweep.dart';

const _issue = 'octo/notes#12';
const _pull = 'octo/notes#21';
const _lastIssue = 'Follow-up number 21 from the review';
// The letters of a title a row always shows.
const _leastLetters = 12;
// The narrowest a computer lets the window get (linux/runner/my_application.cc).
const _leastWindow = 640.0;

// Real letters: the test font's are far wider than any real one's.
Future<void> _loadInter() async {
  final inter = FontLoader(Font.family);
  for (final face in const ['Regular', 'Medium', 'SemiBold']) {
    inter.addFont(File('fonts/Inter-$face.ttf').readAsBytes().then(ByteData.sublistView));
  }
  await inter.load();
}

IssueSummary _summary(int number, String title, List<String> labels, List<String> people) =>
    IssueSummary(
      issue: 'octo/notes#$number',
      title: title,
      state: 'open',
      labels: labels,
      assignees: people,
      updatedAt: '2026-12-08T10:00:00Z',
      pending: number == 1234,
    );

// The sample issues under one with everything a row can hold, and enough after them to scroll.
FakeBackend _backend() {
  final fake = FakeBackend();
  fake.github.list
    ..insert(
      0,
      _summary(
        1234,
        'Quarterly planning page loses its cover after a sync',
        ['bug', 'needs-review', 'sync', 'ui', 'windows'],
        ['ada', 'grace'],
      ),
    )
    ..addAll([
      for (var at = 40; at > 20; at--) _summary(at, 'Follow-up number $at from the review', [], []),
    ]);
  fake.github.jobsOf[301] = [
    for (final (id, name) in const [(7001, 'build'), (7002, 'lint')])
      JobInfo(
        id: id,
        name: name,
        status: 'completed',
        conclusion: id == 7001 ? 'failure' : 'success',
        durationSecs: 40,
        steps: const [],
        url: 'https://github.com/octo/notes/actions',
      ),
  ];
  return fake;
}

Future<void> _pump(WidgetTester tester, void Function() open, {FakeBackend? backend}) async {
  await pumpShell(tester, backend: backend ?? _backend(), size: const Size(1440, 900));
  open();
  await tester.pumpAndSettle();
}

Future<void> _sweep(
  WidgetTester tester, {
  required Future<void> Function() open,
  required Future<void> Function(String at) check,
  Iterable<double> widths = sweepWidths,
}) => sweep(tester, open: open, check: check, widths: widths, leastDesktop: _leastWindow);

// How many of a title's letters its row shows, all of them when none is cut.
int _shownLetters(RenderParagraph title) {
  final whole = title.text.toPlainText().length;
  if (!title.didExceedMaxLines) return whole;
  final end = title.getPositionForOffset(Offset(title.size.width - 1, title.size.height - 1));
  // The ellipsis takes the last one's place.
  return end.offset - 1;
}

void _expectReadable(WidgetTester tester, Type row, String at) {
  for (final element in find.byType(row).evaluate()) {
    final title = find
        .descendant(of: find.byWidget(element.widget), matching: find.byType(RichText))
        .evaluate()
        .map((each) => each.renderObject! as RenderParagraph)
        .firstWhere((each) => each.text.style?.fontSize == Font.ui + 1);
    final words = title.text.toPlainText();
    expect(
      _shownLetters(title),
      greaterThanOrEqualTo(math.min(words.length, _leastLetters)),
      reason: '"$words" $at',
    );
  }
}

// In the window, whole from side to side, and a press lands on it. In a window under 640 px high
// large text may leave it a scroll away.
Future<void> _expectInWindow(WidgetTester tester, Finder finder, String at) async {
  expect(finder, findsOneWidget, reason: at);
  if (tester.view.physicalSize.height < 640) {
    await tester.ensureVisible(finder);
    await tester.pumpAndSettle();
  }
  final box = tester.getRect(finder);
  expect(box.left, greaterThanOrEqualTo(0), reason: at);
  expect(box.right, lessThanOrEqualTo(tester.view.physicalSize.width), reason: at);
  expect(finder.hitTestable(), findsOneWidget, reason: at);
}

// Moves what is under the window's middle on, as a finger or a wheel does.
Future<void> _moveOn(WidgetTester tester, Offset from) async {
  if (touchPlatform) {
    await tester.dragFrom(from, Offset(0, -math.min(200.0, from.dy - 20)));
  } else {
    final mouse = TestPointer(1, PointerDeviceKind.mouse)..hover(from);
    await tester.sendEventToBinding(mouse.scroll(const Offset(0, 200)));
  }
  await tester.pumpAndSettle();
}

Future<bool> _reaches(WidgetTester tester, Finder wanted, {int moves = 30}) async {
  final size = tester.view.physicalSize;
  final from = Offset(size.width * 0.6, size.height * 0.55);
  for (var at = 0; at < moves; at++) {
    if (wanted.hitTestable().evaluate().isNotEmpty) return true;
    await _moveOn(tester, from);
  }
  return wanted.hitTestable().evaluate().isNotEmpty;
}

typedef _View = ({String name, void Function(WidgetTester tester) open, Type? row, String? action});

final List<_View> _views = [
  (
    name: 'Issues',
    open: (tester) => shellWorkspace(tester).openIssues(),
    row: IssueRow,
    action: 'New issue',
  ),
  (
    name: 'Issues with one open',
    open: (tester) {
      shellWorkspace(tester)
        ..openIssues()
        ..issuesOf(localSection).selected.value = _issue;
    },
    row: IssueRow,
    action: 'New issue',
  ),
  (
    name: 'the Board',
    open: (tester) => shellWorkspace(tester).openIssues(localSection, true),
    row: null,
    action: 'New issue',
  ),
  (
    name: 'the Board with an issue open',
    open: (tester) {
      shellWorkspace(tester)
        ..openIssues(localSection, true)
        ..issuesOf(localSection).selected.value = _issue;
    },
    row: null,
    action: 'New issue',
  ),
  (
    name: 'Pull requests',
    open: (tester) => shellWorkspace(tester).openPulls(localSection),
    row: PullRow,
    action: null,
  ),
  (
    name: 'Pull requests with one open',
    open: (tester) => shellWorkspace(tester).openPull(localSection, _pull),
    row: PullRow,
    action: null,
  ),
  (
    name: 'CI runs',
    open: (tester) => shellWorkspace(tester).openRuns(localSection),
    row: RunRow,
    action: null,
  ),
  (
    name: 'Code',
    open: (tester) => shellWorkspace(tester).openCode(localSection),
    row: null,
    action: null,
  ),
  (
    name: 'Branches',
    open: (tester) => shellWorkspace(tester).openCode(localSection, CodeItem.branches),
    row: BranchRow,
    action: null,
  ),
];

void main() {
  setUpAll(_loadInter);

  for (final view in _views) {
    testWidgets('${view.name} fits every window at every text size', (tester) async {
      await _sweep(
        tester,
        open: () => _pump(tester, () => view.open(tester)),
        check: (at) async {
          if (view.row case final row?) _expectReadable(tester, row, at);
          if (view.action case final action?) await _expectInWindow(tester, find.text(action), at);
          await _expectInWindow(tester, find.byType(RepoFilter), at);
        },
      );
    }, timeout: const Timeout(Duration(minutes: 5)));
  }

  testWidgets('an open run fits every window at every text size', (tester) async {
    await _sweep(
      tester,
      open: () => _pump(
        tester,
        () => shellWorkspace(tester).openRun(localSection, 'octo/notes', 301, 'CI'),
      ),
      check: (at) async {
        expect(find.text('Re-run failed jobs'), findsOneWidget, reason: at);
      },
    );
  }, timeout: const Timeout(Duration(minutes: 5)));

  testWidgets('an open pull request fits every window while offline', (tester) async {
    await _sweep(
      tester,
      open: () => _pump(
        tester,
        () => shellWorkspace(tester).openPull(localSection, _pull),
        backend: _backend()..github.liveOffline = true,
      ),
      check: (_) async {},
    );
  }, timeout: const Timeout(Duration(minutes: 5)));

  testWidgets('Manage repository keeps a secret’s name whole and its buttons in the window', (
    tester,
  ) async {
    await _sweep(
      tester,
      open: () => _pump(tester, () => shellWorkspace(tester).openAdmin('octo/notes')),
      check: (at) async {
        final name = find.text('DEPLOY_KEY', skipOffstage: false);
        expect(
          tester.renderObject<RenderParagraph>(name).size.height,
          lessThan(tester.platformDispatcher.textScaleFactor * Font.ui * 1.9),
          reason: at,
        );
        for (final words in const ['Replace…', 'Delete…']) {
          final button = tester.getRect(find.text(words, skipOffstage: false).first);
          expect(button.right, lessThanOrEqualTo(tester.view.physicalSize.width), reason: at);
        }
      },
    );
  }, timeout: const Timeout(Duration(minutes: 5)));

  testWidgets('the whole list of issues can be reached from its middle', (tester) async {
    await _sweep(
      tester,
      widths: const [390, 1112],
      open: () => _pump(tester, () => shellWorkspace(tester).openIssues()),
      check: (at) async {
        expect(await _reaches(tester, find.text(_lastIssue)), isTrue, reason: at);
      },
    );
  }, timeout: const Timeout(Duration(minutes: 5)));

  for (final (size, scale) in const [(Size(740, 360), 1.0), (Size(360, 640), 2.0)]) {
    testWidgets('on a phone of $size at ${scale}x one swipe brings an issue into reach', (
      tester,
    ) async {
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await _pump(tester, () => shellWorkspace(tester).openIssues());
      tester.view.physicalSize = size;
      await tester.pumpAndSettle();

      await tester.dragFrom(
        Offset(size.width / 2, size.height * 0.6),
        Offset(0, -size.height * 0.5),
      );
      await tester.pumpAndSettle();

      expect(find.byType(IssueRow).hitTestable(), findsWidgets);
    });
  }

  testWidgets('on a phone the header comes back once the list is at its start', (tester) async {
    await _pump(tester, () => shellWorkspace(tester).openIssues());
    tester.view.physicalSize = const Size(390, 700);
    await tester.pumpAndSettle();
    final top = tester.getTopLeft(find.byType(RepoFilter));

    await tester.fling(find.byType(IssueRow).at(1), const Offset(0, -300), 1500);
    await tester.pumpAndSettle();
    expect(find.byType(RepoFilter).hitTestable(), findsNothing);

    for (var at = 0; at < 4; at++) {
      await tester.flingFrom(const Offset(200, 300), const Offset(0, 300), 3000);
      await tester.pumpAndSettle();
    }
    expect(tester.getTopLeft(find.byType(RepoFilter)), top);
  });

  testWidgets('a Board’s columns keep their own places under the header', (tester) async {
    await _pump(tester, () => shellWorkspace(tester).openIssues(localSection, true));
    tester.view.physicalSize = const Size(390, 640);
    await tester.pumpAndSettle();
    final columns = find.descendant(
      of: find.byType(IssuesListing),
      matching: find.byWidgetPredicate(
        (each) => each is ListView && each.scrollDirection == Axis.vertical,
      ),
    );
    ScrollPosition placeOf(int column) => tester
        .state<ScrollableState>(
          find.descendant(of: columns.at(column), matching: find.byType(Scrollable)).first,
        )
        .position;
    expect(columns.evaluate().length, greaterThan(1));

    for (var at = 0; at < 6; at++) {
      await tester.dragFrom(const Offset(120, 420), const Offset(0, -200));
      await tester.pumpAndSettle();
    }

    expect(placeOf(0).extentAfter, 0);
    expect(placeOf(1).pixels, 0);
  });

  testDesktop(
    'an issue open in a narrow window takes the list’s place, and Escape brings it back',
    (tester) async {
      await _pump(tester, () => shellWorkspace(tester).openIssues());
      tester.view.physicalSize = const Size(900, 700);
      await tester.pumpAndSettle();
      await _moveOn(tester, tester.getCenter(find.byType(IssueRow).at(3)));
      final place = tester.getTopLeft(find.byType(IssueRow).at(4));

      await tester.tap(find.byType(IssueRow).at(4));
      await tester.pumpAndSettle();
      expect(find.byType(IssueDetailPane), findsOneWidget);
      expect(find.byType(IssueRow).hitTestable(), findsNothing);

      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.byType(IssueDetailPane), findsNothing);
      expect(tester.getTopLeft(find.byType(IssueRow).at(4)), place);
    },
  );

  testDesktop('a comment half typed stays as the window narrows past the list', (tester) async {
    await _pump(tester, () {
      shellWorkspace(tester)
        ..openIssues()
        ..issuesOf(localSection).selected.value = _issue;
    });
    final box = find.descendant(
      of: find.byType(IssueDetailPane),
      matching: find.byType(EditableText),
    );
    await tester.ensureVisible(box.last);
    await tester.enterText(box.last, 'Half a thought');

    for (final width in const [900.0, 1440.0]) {
      tester.view.physicalSize = Size(width, 900);
      await tester.pumpAndSettle();
      expect(find.text('Half a thought'), findsOneWidget);
    }
    // Escape leaves the field first, so the words aren't dropped with the pane.
    tester.view.physicalSize = const Size(900, 900);
    await tester.pumpAndSettle();
    await tester.showKeyboard(box.last);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Half a thought'), findsOneWidget);
  });

  testDesktop('from 1112 px a list keeps its place beside the open item', (tester) async {
    for (final (open, row, pane) in <(void Function(), Type, Type)>[
      (
        () => shellWorkspace(tester)
          ..openIssues()
          ..issuesOf(localSection).selected.value = _issue,
        IssueRow,
        IssueDetailPane,
      ),
      (() => shellWorkspace(tester).openPull(localSection, _pull), PullRow, PullDetailPane),
    ]) {
      await _pump(tester, open);
      for (final width in const [1112.0, 1440.0]) {
        tester.view.physicalSize = Size(width, 800);
        await tester.pumpAndSettle();
        final list = tester.getRect(find.byType(row).first);
        expect(list.right, lessThanOrEqualTo(tester.getRect(find.byType(pane)).left));
        expect(find.byType(row).first.hitTestable(), findsOneWidget);
      }
    }
  });

  for (final (size, scale) in const [(Size(320, 568), 1.0), (Size(390, 844), 2.0)]) {
    testWidgets('a pull request’s Merge box and diff can be reached at $size, ${scale}x', (
      tester,
    ) async {
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await _pump(tester, () => shellWorkspace(tester).openPull(localSection, _pull));
      tester.view.physicalSize = size;
      await tester.pumpAndSettle();

      final merge = find.widgetWithText(LabelButton, 'Merge pull request');
      expect(await _reaches(tester, merge), isTrue);

      // The strip stays in reach over the tab, and scrolls sideways.
      final strip = find.text('Files changed');
      await tester.dragUntilVisible(strip, find.text('Conversation'), const Offset(-60, 0));
      await tester.pumpAndSettle();
      await tester.tap(strip);
      await tester.pumpAndSettle();
      expect(await _reaches(tester, find.byType(DiffLineRow)), isTrue);
    });
  }

  testWidgets('the sidebar behind a dialog keeps its room with the keyboard up', (tester) async {
    await _pump(tester, () {});
    tester.view.physicalSize = const Size(740, 360);
    await tester.pumpAndSettle();
    for (final keyboard in const [200.0, 300.0]) {
      tester.view.viewInsets = FakeViewPadding(bottom: keyboard);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull, reason: '$keyboard');
    }
  });
}
