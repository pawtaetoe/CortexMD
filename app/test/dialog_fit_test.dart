// Dialogs in small windows: at every size and text size, with a finger's keyboard open, the
// last button of each scrolls into reach and works; what is typed stays when a window crosses
// between the phone's card and the wide one; and a long list of repositories can be chosen from.
import 'dart:async';
import 'dart:io';

import 'package:cortexmd/src/core/incoming_shares.dart';
import 'package:cortexmd/src/rust/api/people.dart';
import 'package:cortexmd/src/rust/api/saved_views.dart';
import 'package:cortexmd/src/rust/api/sharing.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/rust/api/vaults.dart';
import 'package:cortexmd/src/state/folder_state.dart';
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/calendar/calendar_dialogs.dart';
import 'package:cortexmd/src/ui/calendar/new_event_dialog.dart';
import 'package:cortexmd/src/ui/confirm.dart';
import 'package:cortexmd/src/ui/folder/view_editors.dart';
import 'package:cortexmd/src/ui/github/link_repos.dart';
import 'package:cortexmd/src/ui/github/new_issue_dialog.dart';
import 'package:cortexmd/src/ui/github/new_pull_dialog.dart';
import 'package:cortexmd/src/ui/join_sheet.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/kit/app_scroll.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/layout.dart';
import 'package:cortexmd/src/ui/page/move_picker.dart';
import 'package:cortexmd/src/ui/page/template_dialog.dart';
import 'package:cortexmd/src/ui/share/share_dialog.dart';
import 'package:cortexmd/src/ui/share_sheet.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/spaces/space_dialogs.dart';
import 'package:cortexmd/src/ui/tasks/new_task_dialog.dart';
import 'package:cortexmd/src/ui/vaults/vault_panel.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/sweep.dart';

// A phone's keyboard, upright and on its side.
double _keyboard(Size window) => window.height > window.width ? 300 : 200;

const _team = SpaceInfo(
  slug: 'team',
  name: 'Team',
  role: 'owner',
  agents: 'read_write',
  archived: false,
  members: 2,
  repos: [],
);

const _link = JoinLink(
  server: 'https://other.example.com',
  host: 'other.example.com',
  code: 'K7QDM-2XPWB',
  reset: false,
  device: false,
);

const _filters = [
  FolderViewFilter(property: 'status', condition: 'is', value: 'review'),
  FolderViewFilter(property: 'title', condition: 'contains', value: 'plan'),
  FolderViewFilter(property: 'status', condition: 'is not'),
  FolderViewFilter(property: 'title', condition: 'is not empty'),
  FolderViewFilter(property: 'tags', condition: 'contains', value: 'needs-review'),
  FolderViewFilter(property: 'date', condition: 'before', value: '2026-12-08'),
];

// Three names that differ only at their ends.
const _repos = [
  'octo-engineering/quarterly-infrastructure-one',
  'octo-engineering/quarterly-infrastructure-two',
  'octo-engineering/quarterly-infrastructure-six',
];

typedef _Open = Future<Object?> Function(BuildContext context, Workspace workspace);

class _Dialog {
  const _Dialog(this.name, this.open, this.last, {this.fields = const [], this.pick});

  final String name;
  final _Open open;
  // The words of its last button.
  final String last;
  // Typed into its fields in order, so that its action has what it needs.
  final List<String> fields;
  // Tapped first, for a dialog that asks for a choice.
  final String? pick;
}

FakeBackend _backend() => FakeBackend(paired: true)
  ..spaceList.add(_team)
  ..pages['space:team'] = {}
  ..members['team'] = [
    const SpaceMember(
      user: 'ada',
      name: 'Ada Lovelace',
      email: 'ada@example.com',
      role: 'owner',
      guest: false,
    ),
    const SpaceMember(
      user: 'grace',
      name: 'Grace Hopper',
      email: 'grace@example.com',
      role: 'editor',
      guest: false,
    ),
  ];

FolderState _folder(Workspace workspace) {
  final folder = FolderState(workspace.backend, 'Projects.md', layout: PageMode.table);
  addTearDown(folder.dispose);
  folder.change(folder.view.value.copyFilters(_filters));
  return folder;
}

extension on SavedFolderView {
  SavedFolderView copyFilters(List<FolderViewFilter> filters) =>
      SavedFolderView(name: name, layout: layout, filters: filters, sorts: sorts);
}

final _dialogs = [
  _Dialog(
    'New pull request',
    (context, workspace) => showNewPull(
      context,
      workspace,
      section: localSection,
      repos: const ['octo/notes'],
      repo: 'octo/notes',
    ),
    'Create pull request',
  ),
  _Dialog(
    'New issue',
    (context, workspace) => showNewIssue(context, workspace, workspace.issuesOf(localSection)),
    'Create issue',
    fields: ['Sync drops a paragraph'],
  ),
  _Dialog(
    'New event',
    (context, workspace) => showNewEvent(
      context,
      day: '2026-12-08',
      calendar: workspace.calendar,
      workspace: workspace,
    ),
    'Make event',
    fields: ['Dentist'],
  ),
  _Dialog('New calendar', showNewCalendar, 'Make calendar', fields: ['Work']),
  _Dialog('New task', showNewTask, 'Add task', fields: ['Call Mum']),
  _Dialog(
    'Join',
    (context, workspace) =>
        showPanel<void>(context, (_) => JoinSheet(workspace: workspace, link: _link)),
    'Join',
    fields: ['correct horse battery', 'Phone'],
  ),
  _Dialog('New space', showNewSpace, 'Make space', fields: ['Marketing']),
  _Dialog(
    'Transfer space',
    (context, workspace) => showTransferSpace(context, workspace, _team),
    'Transfer',
    pick: 'Grace Hopper',
  ),
  _Dialog(
    'Incoming share',
    (context, workspace) => showShareSheet(
      context,
      workspace,
      const IncomingShare(text: 'A first line\nA second line\nA third line\nA fourth line'),
    ),
    'Save as new page',
  ),
  _Dialog(
    'Typed confirm',
    (context, _) => confirmTyped(
      context,
      title: 'Make octo/notes public?',
      body: 'Anyone can read its code, issues and history from then on.',
      action: 'Make repository public',
      name: 'octo/notes',
    ),
    'Make repository public',
    fields: ['octo/notes'],
  ),
  _Dialog(
    'New from template',
    (context, workspace) =>
        showTemplateDialog(context, workspace, 'Templates/Meeting.md', 'Meeting'),
    'Create page',
    fields: ['Monday'],
  ),
];

// The app's own letters: the test font's are far wider than any real one's.
Future<void> _loadInter() async {
  final inter = FontLoader(Font.family);
  for (final face in const ['Regular', 'Medium', 'SemiBold']) {
    inter.addFont(File('fonts/Inter-$face.ttf').readAsBytes().then(ByteData.sublistView));
  }
  await inter.load();
}

// Opens `open` in the app's look over an empty page, so only the dialog is laid out, in a
// window of `size` with the keyboard up on a touch screen.
Future<void> _pump(
  WidgetTester tester,
  _Open open, {
  FakeBackend? backend,
  Size size = const Size(390, 844),
}) async {
  tester.view
    ..physicalSize = size
    ..devicePixelRatio = 1
    ..viewInsets = FakeViewPadding.zero;
  addTearDown(tester.view.reset);
  final workspace = Workspace(backend ?? _backend());
  await workspace.start();
  await workspace.issuesOf(localSection).open();
  await tester.pumpWidget(_Host(key: UniqueKey(), workspace: workspace));
  await _openOver(tester, find.byType(Placeholder), open, workspace);
}

// The app's look over an empty page; takes its workspace down as it goes.
class _Host extends StatefulWidget {
  const _Host({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<_Host> createState() => _HostState();
}

class _HostState extends State<_Host> {
  @override
  void dispose() {
    widget.workspace.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
    scrollBehavior: const AppScrollBehavior(),
    builder: (context, child) => Themed(theme: widget.workspace.appearance.theme, child: child!),
    home: const Material(child: Placeholder()),
  );
}

Future<void> _openOver(WidgetTester tester, Finder page, _Open open, Workspace workspace) async {
  unawaited(open(tester.element(page), workspace));
  await tester.pumpAndSettle();
  if (touchPlatform) {
    tester.view.viewInsets = FakeViewPadding(bottom: _keyboard(tester.view.physicalSize));
  }
  await tester.pumpAndSettle();
}

// The open dialog's part of `finder`: in a card, or in the one dialog that is a phone's sheet.
Finder _inDialog(Finder finder) => find.descendant(
  of: find.byWidgetPredicate((widget) => widget is PanelCard || widget is TemplateDialog),
  matching: finder,
);

Finder _button(String words) =>
    _inDialog(find.ancestor(of: find.text(words), matching: find.byType(LabelButton)));

Future<void> _fill(WidgetTester tester, _Dialog dialog) async {
  for (final (at, text) in dialog.fields.indexed) {
    await tester.enterText(_inDialog(find.byType(TextField)).at(at), text);
  }
  if (dialog.pick case final pick?) {
    await tester.ensureVisible(find.text(pick));
    await tester.tap(find.text(pick));
  }
  await tester.pumpAndSettle();
}

// The part of the window the keyboard leaves.
double _foot(WidgetTester tester) =>
    tester.view.physicalSize.height - tester.view.viewInsets.bottom;

Future<void> _expectReached(WidgetTester tester, Finder button, String at) async {
  expect(button, findsOneWidget, reason: at);
  // Its middle: at a large text size a button can be taller than what the keyboard leaves.
  await Scrollable.ensureVisible(tester.element(button), alignment: 0.5);
  await tester.pump();
  expect(button.hitTestable(), findsOneWidget, reason: at);
  expect(tester.getCenter(button).dy, lessThan(_foot(tester)), reason: at);
}

// Narrows a wide window to a phone's and back: the words stay typed, and `field` focused.
Future<void> _expectKept(WidgetTester tester, Finder field, List<String> typed) async {
  final node = tester.widget<EditableText>(field).focusNode;
  for (final width in const [600.0, 834.0]) {
    tester.view.physicalSize = Size(width, 1112);
    await tester.pumpAndSettle();
    final fault = tester.takeException();
    for (final text in typed) {
      expect(_inDialog(find.widgetWithText(TextField, text)), findsOneWidget, reason: 'at $width');
    }
    expect(node.hasPrimaryFocus, isTrue, reason: 'at $width');
    expect(fault, isNull, reason: 'at $width');
  }
}

void main() {
  setUpAll(_loadInter);

  for (final dialog in _dialogs) {
    testWidgets('${dialog.name}: the last button is in reach at every size', (tester) async {
      await sweep(
        tester,
        open: () => _pump(tester, dialog.open),
        check: (at) => _expectReached(tester, _button(dialog.last), at),
      );
    });

    for (final size in const [Size(360, 640), Size(740, 360)]) {
      testWidgets('${dialog.name}: on a ${size.width.toInt()} px phone with the keyboard up, a '
          'finger scrolls to the last button and it works', (tester) async {
        await _pump(tester, dialog.open, size: size);
        await _fill(tester, dialog);
        // In the dialog's margin, clear of its fields; a sheet is narrower than a wide phone.
        final x = tester.getTopLeft(_inDialog(find.byType(SingleChildScrollView)).first).dx + 8;
        for (var drags = 0; drags < 20; drags++) {
          await tester.dragFrom(Offset(x, _foot(tester) - 8), const Offset(0, -40));
          await tester.pumpAndSettle();
        }
        await tester.tap(_button(dialog.last).hitTestable());
        await tester.pumpAndSettle();
        expect(_button(dialog.last), findsNothing);
      });
    }

    if (dialog.fields.isEmpty) continue;
    testWidgets('${dialog.name}: what is typed and the focus stay as the window crosses a '
        'phone’s width', (tester) async {
      // Over the whole app, whose layout changes behind the dialog.
      await pumpShell(tester, backend: _backend(), size: const Size(834, 1112));
      final workspace = shellWorkspace(tester);
      await workspace.issuesOf(localSection).open();
      await _openOver(tester, find.byType(Shell), dialog.open, workspace);
      await _fill(tester, dialog);
      final field = _inDialog(find.byType(EditableText)).first;
      await tester.tap(field);
      await tester.pumpAndSettle();
      await _expectKept(tester, field, dialog.fields);
    });
  }

  // Their fields keep what is typed themselves, not the dialog.
  for (final (name, open) in <(String, _Open)>[
    ('Share', (context, workspace) => showShareDialog(context, workspace, 'server:Roadmap.md')),
    ('Members', (context, workspace) => showMembers(context, workspace, _team)),
  ]) {
    testWidgets('$name: who is typed and the focus stay as the window crosses a phone’s width', (
      tester,
    ) async {
      await pumpShell(tester, backend: _backend(), size: const Size(834, 1112));
      await _openOver(tester, find.byType(Shell), open, shellWorkspace(tester));
      final field = _inDialog(find.byType(EditableText)).first;
      await tester.enterText(field, 'alan@example.com');
      await tester.pumpAndSettle();
      await _expectKept(tester, field, ['alan@example.com']);
    });
  }

  testWidgets('a person’s name shows whole beside their level at any text size', (tester) async {
    final backend = _backend()
      ..shares['server:Roadmap.md'] = [
        const DirectAccess(
          user: 'grace',
          name: 'Grace Hopper',
          email: 'grace@example.com',
          level: 'comment',
          guest: false,
        ),
      ];
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    for (final open in <_Open>[
      (context, workspace) => showShareDialog(context, workspace, 'server:Roadmap.md'),
      (context, workspace) => showMembers(context, workspace, _team),
    ]) {
      for (final width in const [320.0, 390.0, 834.0]) {
        for (final scale in const [1.0, 1.3, 2.0]) {
          tester.platformDispatcher.textScaleFactorTestValue = scale;
          await _pump(tester, open, backend: backend, size: Size(width, 844));
          expect(tester.takeException(), isNull, reason: '$width at $scale');
          final name = tester.renderObject<RenderParagraph>(
            find.descendant(
              of: _inDialog(find.text('Grace Hopper')),
              matching: find.byType(RichText),
            ),
          );
          expect(
            name.size.width,
            greaterThanOrEqualTo(name.getMaxIntrinsicWidth(double.infinity)),
            reason: '$width at $scale',
          );
        }
      }
    }
  });

  for (final (name, open) in <(String, _Open)>[
    (
      'The page picker',
      (context, workspace) => showMovePicker(context, workspace, 'Projects/Native app.md'),
    ),
    ('Link repositories', (context, workspace) => showLinkRepos(context, workspace, localSection)),
  ]) {
    testWidgets('$name fits at every size', (tester) async {
      await sweep(tester, open: () => _pump(tester, open), check: (_) async {});
    });
  }

  testWidgets('Notes folders: Open another folder… is in reach with ten folders', (tester) async {
    final backend = _backend()
      ..vaults = [
        for (var at = 0; at < 10; at++)
          KnownVault(root: '/notes/$at', name: 'Notes $at', open: at == 0),
      ];
    await sweep(
      tester,
      open: () => _pump(tester, showVaultPanel, backend: backend),
      check: (at) => _expectReached(tester, _button('Open another folder…'), at),
    );
  });

  group('Filter', () {
    Future<void> open(WidgetTester tester) =>
        _pump(tester, (context, workspace) => showFilterEditor(context, _folder(workspace)));

    testWidgets('six filters stay inside the panel, and Add a filter is in reach', (tester) async {
      await sweep(
        tester,
        open: () => open(tester),
        check: (at) async {
          final panel = tester.getRect(find.byType(PanelCard));
          final removes = find.bySemanticsLabel(RegExp('^Remove the filter on'));
          expect(removes, findsNWidgets(_filters.length), reason: at);
          for (var each = 0; each < _filters.length; each++) {
            final remove = tester.getRect(removes.at(each));
            expect(remove.right, lessThanOrEqualTo(panel.right), reason: at);
          }
          await _expectReached(tester, _button('Add a filter'), at);
        },
      );
    });

    for (final width in const [320.0, 390.0]) {
      testWidgets('a value shows whole on a $width px phone', (tester) async {
        await open(tester);
        tester.view.physicalSize = Size(width, 844);
        await tester.pumpAndSettle();
        final value = tester.renderObject<RenderParagraph>(
          find.descendant(of: find.text('Review'), matching: find.byType(RichText)),
        );
        expect(value.didExceedMaxLines, isFalse);
        expect(value.size.width, greaterThanOrEqualTo(value.getMaxIntrinsicWidth(double.infinity)));
        expect(tester.getSize(find.widgetWithText(TextField, 'plan')).width, greaterThan(8 * 14));
      });
    }

    testWidgets('on a 320 px phone, of two filters alike the one removed goes', (tester) async {
      late final FolderState folder;
      await _pump(tester, (context, workspace) {
        folder = _folder(workspace)
          ..change(
            const SavedFolderView(
              name: 'All',
              layout: 'table',
              filters: [
                FolderViewFilter(property: 'title', condition: 'contains', value: 'Ada'),
                FolderViewFilter(property: 'title', condition: 'contains', value: 'Grace'),
              ],
              sorts: [],
            ),
          );
        return showFilterEditor(context, folder);
      }, size: const Size(320, 640));
      await tester.tap(find.bySemanticsLabel('Remove the filter on Name').first.hitTestable());
      await tester.pumpAndSettle();
      expect(folder.view.value.filters.single.value, 'Grace');
      expect(find.widgetWithText(TextField, 'Grace'), findsOneWidget);
      expect(find.widgetWithText(TextField, 'Ada'), findsNothing);
    });

    testDesktop('stays on one line on a computer', (tester) async {
      await _pump(
        tester,
        (context, workspace) => showFilterEditor(context, _folder(workspace)),
        size: const Size(1440, 900),
      );
      final value = tester.getCenter(find.widgetWithText(TextField, 'plan'));
      expect(tester.getCenter(find.bySemanticsLabel('Property: Name. Change').first).dy, value.dy);
    });
  });

  group('three repositories with long names:', () {
    FakeBackend several() => _backend()..github.repos = [..._repos];

    Future<void> choose(WidgetTester tester) async {
      await tester.tap(_inDialog(find.text(_repos.first)));
      await tester.pumpAndSettle();
      await tester.tap(find.text(_repos.last));
      await tester.pumpAndSettle();
      expect(_inDialog(find.text(_repos.last)), findsOneWidget);
    }

    testWidgets('each shows whole on a small phone at a large text size', (tester) async {
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await _pump(
        tester,
        (context, workspace) => showNewIssue(context, workspace, workspace.issuesOf(localSection)),
        backend: several(),
        size: const Size(320, 640),
      );
      await tester.tap(_inDialog(find.text(_repos.first)));
      await tester.pumpAndSettle();
      for (final repo in _repos) {
        for (final shown in find.text(repo).evaluate()) {
          final words = shown.renderObject! as RenderParagraph;
          expect(words.didExceedMaxLines, isFalse, reason: repo);
        }
      }
      expect(find.text(_repos.first), findsNWidgets(2));
    });

    testWidgets('the third is where a new issue goes', (tester) async {
      final backend = several();
      await _pump(
        tester,
        (context, workspace) => showNewIssue(context, workspace, workspace.issuesOf(localSection)),
        backend: backend,
      );
      await choose(tester);
      await tester.enterText(_inDialog(find.byType(TextField)).first, 'Sync drops a paragraph');
      await tester.ensureVisible(_button('Create issue'));
      await tester.tap(_button('Create issue'));
      await tester.pumpAndSettle();
      expect(backend.github.created.single.$1, _repos.last);
    });

    testWidgets('the third is where a new pull request goes', (tester) async {
      final backend = several();
      await _pump(
        tester,
        (context, workspace) => showNewPull(
          context,
          workspace,
          section: localSection,
          repos: _repos,
          repo: _repos.first,
        ),
        backend: backend,
      );
      await choose(tester);
      await tester.ensureVisible(_button('Create pull request'));
      await tester.tap(_button('Create pull request'));
      await tester.pumpAndSettle();
      expect(backend.github.createdPulls.single.repo, _repos.last);
    });
  });
}
