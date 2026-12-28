// A dialog closed while it saves: the save that ends as the dialog fades out closes nothing
// else, neither the page under it nor the app, and a refused one still says why.
import 'dart:async';

import 'package:cortexmd/src/core/incoming_shares.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/github_live.dart';
import 'package:cortexmd/src/rust/api/people.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/state/notices.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/calendar/calendar_dialogs.dart';
import 'package:cortexmd/src/ui/calendar/new_event_dialog.dart';
import 'package:cortexmd/src/ui/github/branch_actions.dart';
import 'package:cortexmd/src/ui/github/branches_view.dart';
import 'package:cortexmd/src/ui/github/issues_view.dart';
import 'package:cortexmd/src/ui/github/link_repos.dart';
import 'package:cortexmd/src/ui/github/new_issue_dialog.dart';
import 'package:cortexmd/src/ui/github/new_pull_dialog.dart';
import 'package:cortexmd/src/ui/github/pull_detail.dart';
import 'package:cortexmd/src/ui/github/pull_edit_dialog.dart';
import 'package:cortexmd/src/ui/github/review_bar.dart';
import 'package:cortexmd/src/ui/join_sheet.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/page/conflict_compare.dart';
import 'package:cortexmd/src/ui/page/template_dialog.dart';
import 'package:cortexmd/src/ui/phone/capture_sheet.dart';
import 'package:cortexmd/src/ui/share_sheet.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/spaces/space_dialogs.dart';
import 'package:cortexmd/src/ui/tasks/new_task_dialog.dart';
import 'package:cortexmd/src/ui/vaults/vault_panel.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _repo = 'octo/notes';
const _pull = '$_repo#21';

const _phone = Size(390, 844);

const _refusal = BridgeError(code: 'IO', message: 'It was refused.');

const _team = SpaceInfo(
  slug: 'team',
  name: 'Team',
  role: 'owner',
  agents: 'read_write',
  archived: false,
  members: 2,
  repos: [],
);

const _grace = SpaceMember(
  user: 'grace',
  name: 'Grace Hopper',
  email: 'grace@example.com',
  role: 'editor',
  guest: false,
);

const _invite = JoinLink(
  server: 'https://other.example.com',
  host: 'other.example.com',
  code: 'INVITE-1',
  reset: false,
  device: false,
);

typedef _Saves = ({
  String name,
  FutureOr<void> Function(BuildContext context, Workspace workspace) open,
  // Typed into its fields, in order.
  List<String> words,
  // Tapped before it saves.
  String? pick,
  // A button's words, or a row's.
  String save,
  // Whether a refusal after closing is expected to be said.
  bool says,
  // How that starts, where it names what was typed.
  String failed,
  // Whether what is typed is lost with the dialog, so closing it asks.
  bool asks,
  Size size,
});

_Saves _dialog(
  String name,
  FutureOr<void> Function(BuildContext context, Workspace workspace) open, {
  required String save,
  List<String> words = const [],
  String? pick,
  bool says = true,
  String failed = '',
  bool? asks,
  Size size = const Size(1440, 900),
}) => (
  asks: asks ?? words.isNotEmpty,
  name: name,
  open: open,
  words: words,
  pick: pick,
  save: save,
  says: says,
  failed: failed,
  size: size,
);

Future<void> _newIssue(BuildContext context, Workspace workspace) async {
  final issues = workspace.issuesOf(localSection);
  await issues.open();
  if (context.mounted) await showNewIssue(context, workspace, issues);
}

Future<void> _editPull(BuildContext context, Workspace workspace) async {
  final pull = await workspace.backend.github.pull(_pull);
  if (context.mounted) await showEditPull(context, workspace, pull, savedLate: (_) {});
}

// The review's bar as a page of its own, as Files changed holds it.
void _reviewPage(BuildContext context, Workspace workspace) {
  final review = workspace.reviewOf(_pull, 'abc123');
  unawaited(review.load());
  unawaited(
    Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => Scaffold(
          body: ReviewBar(workspace: workspace, review: review),
        ),
      ),
    ),
  );
}

final _dialogs = <_Saves>[
  _dialog('Edit pull request', _editPull, words: ['A clearer title'], save: 'Save'),
  _dialog(
    'Finish your review',
    _reviewPage,
    words: ['Two things.'],
    pick: 'Finish review',
    save: 'Submit review',
    asks: false,
  ),
  _dialog(
    'Link repositories',
    (context, workspace) => showLinkRepos(context, workspace, localSection),
    words: ['octo/tools'],
    save: 'Link',
  ),
  _dialog('New calendar', showNewCalendar, words: ['Work'], save: 'Make calendar'),
  _dialog('New space', showNewSpace, words: ['Marketing'], save: 'Make space'),
  _dialog(
    'Transfer ownership',
    (context, workspace) => showTransferSpace(context, workspace, _team),
    pick: 'Grace Hopper',
    save: 'Transfer',
  ),
  _dialog(
    'Save to CortexMD',
    (context, workspace) =>
        showShareSheet(context, workspace, const IncomingShare(text: 'A line to keep')),
    save: 'Save as new page',
    says: false,
  ),
  _dialog(
    'New from template',
    (context, workspace) =>
        showTemplateDialog(context, workspace, 'Templates/Meeting.md', 'Meeting'),
    words: ['Monday'],
    save: 'Create page',
  ),
  _dialog(
    'Notes folders',
    (context, workspace) => showVaultPanel(context, workspace),
    save: 'Work notes',
  ),
  _dialog('Quick capture', showCaptureSheet, words: ['A line to keep'], save: 'Save', size: _phone),
  _dialog(
    'Sign in',
    (context, workspace) =>
        showPanel<void>(context, (_) => JoinSheet(workspace: workspace, link: _invite)),
    words: ['long enough password'],
    save: 'Join',
  ),
  _dialog('New task', showNewTask, words: ['Call Mum'], save: 'Add task'),
  _dialog(
    'New event',
    (context, workspace) => showNewEvent(
      context,
      day: '2026-12-08',
      calendar: workspace.calendar,
      workspace: workspace,
    ),
    words: ['Dentist'],
    save: 'Make event',
    failed: 'Couldn’t make the event “Dentist”. ',
  ),
  _dialog(
    'New issue',
    _newIssue,
    words: ['Crash on start'],
    save: 'Create issue',
    failed: 'Couldn’t create the issue “Crash on start”. ',
  ),
  _dialog(
    'New pull request',
    (context, workspace) => showNewPull(
      context,
      workspace,
      section: localSection,
      repos: const [_repo],
      repo: _repo,
      head: 'feature/import',
    ),
    words: ['Import from a file'],
    save: 'Create pull request',
    failed: 'Couldn’t create the pull request “Import from a file”. ',
  ),
  _dialog(
    'New branch',
    (context, workspace) => showNewBranch(
      context,
      workspace,
      repo: _repo,
      branches: const ['main'],
      start: 'main',
      onMade: () {},
    ),
    words: ['feature/agenda'],
    save: 'Create branch',
    failed: 'Couldn’t create the branch feature/agenda. ',
  ),
];

// A backend whose saves all wait for `held`.
FakeBackend _held(Completer<void> held) {
  final fake = FakeBackend(paired: true)
    ..spaceList.add(_team)
    ..pages['space:team'] = {}
    ..members['team'] = [_grace]
    ..changeGate = held
    ..captureGate = held;
  fake.github
    ..changeGate = held
    ..createGate = held;
  fake.people.joinGate = held;
  return fake;
}

// Opens the dialog, saves, and closes it with Esc, discarding what was typed: it is left
// fading out.
// The navigator and workspace are taken first, as a page over the shell hides it.
Future<(NavigatorState, Workspace)> _closedMidSave(
  WidgetTester tester,
  _Saves dialog,
  Completer<void> held,
) async {
  await pumpShell(tester, backend: _held(held), size: dialog.size);
  final context = tester.element(find.byType(Shell));
  final (navigator, workspace) = (Navigator.of(context), shellWorkspace(tester));
  unawaited(Future.sync(() => dialog.open(context, workspace)));
  await tester.pumpAndSettle();
  if (dialog.pick case final pick?) {
    await tester.tap(find.text(pick));
    await tester.pumpAndSettle();
  }
  final inPanel = _panel(dialog);
  expect(inPanel, findsOneWidget);
  final panel = tester.element(inPanel);
  for (final (index, words) in dialog.words.indexed) {
    await tester.enterText(
      find.descendant(of: inPanel, matching: find.byType(TextField)).at(index),
      words,
    );
  }
  await tester.pump();
  var save = find.descendant(of: inPanel, matching: find.widgetWithText(LabelButton, dialog.save));
  if (save.evaluate().isEmpty) {
    save = find.descendant(of: inPanel, matching: find.text(dialog.save));
  }
  await tester.ensureVisible(save);
  await tester.tap(save);
  await tester.pump();

  await tester.sendKeyEvent(LogicalKeyboardKey.escape);
  if (dialog.asks) await discardTyped(tester);
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 20));
  expect(panel.mounted, isTrue, reason: 'still fading out');
  expect(panelOpen(panel), isFalse);
  return (navigator, workspace);
}

Finder _panel(_Saves dialog) => switch (dialog.name) {
  'Quick capture' => find.byType(CaptureSheet),
  _ => find.byType(PanelCard),
};

List<String> _errors(Workspace workspace) => [
  for (final notice in workspace.notices.shown.value)
    if (notice.tone == NoticeTone.error) notice.words,
];

void main() {
  for (final dialog in _dialogs) {
    testWidgets('${dialog.name}, closed while it saves, leaves what is under it open', (
      tester,
    ) async {
      final held = Completer<void>();
      final (navigator, _) = await _closedMidSave(tester, dialog, held);
      final under = _topPage(navigator);
      expect(under, isNotNull);
      held.complete();
      await tester.pumpAndSettle();
      expect(_panel(dialog), findsNothing);
      expect(_topPage(navigator), same(under));
    });

    if (!dialog.says) continue;
    testWidgets('${dialog.name}, refused after it closed, says why once', (tester) async {
      final held = Completer<void>();
      final (_, workspace) = await _closedMidSave(tester, dialog, held);
      held.completeError(_refusal);
      await tester.pumpAndSettle();
      final said = _errors(workspace).where((words) => words.contains('It was refused.'));
      expect(said, hasLength(1));
      expect(said.single, startsWith(dialog.failed));
    });
  }

  group('Made after the user closed it,', () {
    // Presses `open`, types `words`, saves with `save` and closes; `held` then lets it through.
    Future<void> makeLate(
      WidgetTester tester,
      FakeBackend fake, {
      required Finder open,
      required String words,
      required String save,
    }) async {
      await tester.tap(open);
      await tester.pumpAndSettle();
      final panel = find.byType(PanelCard);
      await tester.enterText(
        find.descendant(of: panel, matching: find.byType(TextField)).first,
        words,
      );
      final held = fake.github.createGate = Completer<void>();
      await tester.tap(
        find.descendant(of: panel, matching: find.widgetWithText(LabelButton, save)),
      );
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await discardTyped(tester);
      await tester.pumpAndSettle();
      expect(panel, findsNothing);
      held.complete();
      await tester.pumpAndSettle();
    }

    List<String> said(Workspace workspace) => [
      for (final notice in workspace.notices.shown.value) notice.words,
    ];

    testWidgets('an issue is listed but doesn’t take over the page', (tester) async {
      final fake = await pumpShell(tester);
      final workspace = shellWorkspace(tester)..openIssues();
      await tester.pumpAndSettle();
      await makeLate(
        tester,
        fake,
        open: find.descendant(of: find.byType(IssuesView), matching: find.text('New issue')),
        words: 'Crash on start',
        save: 'Create issue',
      );
      expect(find.text('Crash on start'), findsOneWidget);
      expect(workspace.issuesOf(localSection).selected.value, isNull);
      expect(said(workspace), [
        'Queued “Crash on start”. It reaches GitHub the next time it syncs.',
      ]);
    });

    testWidgets('a branch is listed', (tester) async {
      final fake = await pumpShell(tester);
      final workspace = shellWorkspace(tester)..openCode(localSection, CodeItem.branches);
      await tester.pumpAndSettle();
      await makeLate(
        tester,
        fake,
        open: find.descendant(of: find.byType(BranchesView), matching: find.text('New branch')),
        words: 'feature/agenda',
        save: 'Create branch',
      );
      expect(
        find.descendant(of: find.byType(BranchesView), matching: find.text('feature/agenda')),
        findsOneWidget,
      );
      expect(said(workspace), ['Created feature/agenda from main.']);
    });

    testWidgets('a pull request leaves the page alone, and its notice opens it', (tester) async {
      final fake = await pumpShell(tester);
      final workspace = shellWorkspace(tester)..openCode(localSection, CodeItem.branches);
      await tester.pumpAndSettle();
      await makeLate(
        tester,
        fake,
        open: find.text('New pull request').first,
        words: 'Import from a file',
        save: 'Create pull request',
      );
      expect(fake.github.createdPulls, hasLength(1));
      expect(find.byType(BranchesView), findsOneWidget);
      expect(find.byType(PullDetailPane), findsNothing);
      expect(said(workspace), ['Created the pull request “Import from a file”.']);
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      expect(find.byType(PullDetailPane), findsOneWidget);
    });

    testWidgets('a pull request takes the banner of its branch away', (tester) async {
      final fake = FakeBackend();
      fake.github.branchList = [
        ...fake.github.branchList,
        BranchInfo(
          repo: _repo,
          name: 'fix/typo',
          sha: 'ddddddd4444',
          committedAt: DateTime.now().toUtc().toIso8601String(),
          protected: false,
          isDefault: false,
        ),
      ];
      await pumpShell(tester, backend: fake);
      shellWorkspace(tester).openPulls(localSection);
      await tester.pumpAndSettle();
      expect(find.textContaining('fix/typo had'), findsOneWidget);
      await makeLate(
        tester,
        fake,
        open: find.text('Edit first…'),
        words: 'Mend a typo',
        save: 'Create pull request',
      );
      expect(find.textContaining('fix/typo had'), findsNothing);
      expect(find.byType(PullDetailPane), findsNothing);
      expect(find.text('Mend a typo'), findsOneWidget);
    });
  });

  group('While it saves,', () {
    // Lets the save end; the button's spinner would never let `pumpAndSettle` end before.
    Future<void> finish(WidgetTester tester, Completer<void> held) async {
      await tester.pump(const Duration(milliseconds: 400));
      held.complete();
      await tester.pumpAndSettle();
    }

    testWidgets('a picker opened over New event goes with it once it is made', (tester) async {
      final held = Completer<void>();
      await pumpShell(tester, backend: _held(held));
      final workspace = shellWorkspace(tester);
      final made = showNewEvent(
        tester.element(find.byType(Shell)),
        day: '2026-12-28',
        calendar: workspace.calendar,
        workspace: workspace,
      );
      await tester.pumpAndSettle();
      await tester.enterText(
        find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField)).first,
        'Dentist',
      );
      await tester.tap(find.text('Make event'));
      await tester.pump();
      await tester.tap(find.text('All day'));
      await finish(tester, held);
      expect(find.byType(PanelCard), findsNothing);
      expect(find.byType(Dialog), findsNothing);
      expect((await made)?.$2, 'Dentist');
      expect(_errors(workspace), isEmpty);
    });

    // Opens New pull request, titled, its save to be held.
    Future<(FakeBackend, Completer<void>)> newPull(WidgetTester tester) async {
      final fake = await pumpShell(tester);
      shellWorkspace(tester).openCode(localSection, CodeItem.branches);
      await tester.pumpAndSettle();
      await tester.tap(find.text('New pull request').first);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField)).first,
        'Import from a file',
      );
      return (fake, fake.github.createGate = Completer<void>());
    }

    testWidgets('a menu open in New pull request goes with it once it is made', (tester) async {
      final (_, held) = await newPull(tester);
      await tester.tap(find.widgetWithText(LabelButton, 'Create pull request'));
      await tester.pump();
      final base = find.descendant(of: find.byType(PanelCard), matching: find.text('main'));
      await tester.tap(base.first);
      await finish(tester, held);
      expect(find.byType(PanelCard), findsNothing);
      expect(find.byType(PullDetailPane), findsOneWidget);
    });

    testWidgets('Enter again makes no second pull request', (tester) async {
      final (fake, held) = await newPull(tester);
      final title = find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField));
      for (var press = 0; press < 2; press++) {
        await tester.showKeyboard(title.first);
        await tester.testTextInput.receiveAction(TextInputAction.done);
        await tester.pump();
      }
      await finish(tester, held);
      expect(fake.github.createdPulls, hasLength(1));
      expect(find.byType(PanelCard), findsNothing);
    });
  });

  for (final refused in [false, true]) {
    testWidgets(
      refused
          ? 'Compare versions, refused after Back closed it, says why once'
          : 'Compare versions, closed by Back while it keeps, leaves what is under it open',
      (tester) async {
        final held = Completer<void>();
        final fake = FakeBackend();
        const copy = 'Journal.conflict-1.md';
        fake.pages['local']![copy] = 'Journal (conflict copy)';
        fake.conflicts[copy] = 'Journal.md';
        await pumpShell(tester, backend: fake);
        await tester.tap(find.descendant(of: find.byType(RowBody), matching: find.text('Journal')));
        await tester.pumpAndSettle();
        fake.saveConflicts.add(copy);
        await tester.enterText(
          find.byWidgetPredicate((w) => w is EditableText && w.controller.text == 'Journal'),
          'Journal 2026',
        );
        await tester.pump(const Duration(seconds: 1));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Compare'));
        await tester.pumpAndSettle();
        final navigator = Navigator.of(tester.element(find.byType(Shell)));
        fake.changeGate = held;
        await tester.tap(find.text('Use my copy'));
        await tester.pump();

        await tester.binding.handlePopRoute();
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 20));
        expect(find.byType(ConflictCompare), findsOneWidget, reason: 'still fading out');
        final under = _topPage(navigator);
        refused ? held.completeError(_refusal) : held.complete();
        await tester.pumpAndSettle();
        expect(find.byType(ConflictCompare), findsNothing);
        expect(_topPage(navigator), same(under));
        expect(
          _errors(shellWorkspace(tester)).where((words) => words.contains('It was refused.')),
          hasLength(refused ? 1 : 0),
        );
      },
    );
  }

  testWidgets('Edit pull request, closed while it saves, shows what was saved', (tester) async {
    final fake = await pumpShell(tester, size: const Size(1440, 1400));
    shellWorkspace(tester).openPulls(localSection);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Week view keeps all-day events'));
    await tester.pumpAndSettle();
    final pane = find.byType(PullDetailPane);
    final edit = find.descendant(of: pane, matching: find.text('Edit'));
    await tester.ensureVisible(edit);
    await tester.tap(edit);
    await tester.pumpAndSettle();
    final fields = find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField));
    await tester.enterText(fields.at(0), 'A clearer title');
    await tester.enterText(fields.at(1), 'A clearer description.');
    final held = fake.github.changeGate = Completer<void>();
    await tester.tap(find.widgetWithText(LabelButton, 'Save'));
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await discardTyped(tester);
    await tester.pumpAndSettle();
    expect(find.byType(PanelCard), findsNothing);
    held.complete();
    await tester.pumpAndSettle();
    expect(find.descendant(of: pane, matching: find.text('A clearer title')), findsWidgets);
    expect(
      find.descendant(
        of: pane,
        matching: find.textContaining('A clearer description.', findRichText: true),
      ),
      findsWidgets,
    );
  });
}

// The route on top, which leaves out a dialog that is fading out; null once the app's own is gone.
Route<Object?>? _topPage(NavigatorState navigator) {
  Route<Object?>? top;
  navigator.popUntil((route) {
    top = route;
    return true;
  });
  return top;
}
