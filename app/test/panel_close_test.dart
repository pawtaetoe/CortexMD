// A dialog closed while it saves: the save that ends as the dialog fades out closes nothing
// else, neither the page under it nor the app.
import 'dart:async';

import 'package:cortexmd/src/core/incoming_shares.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/calendar/calendar_dialogs.dart';
import 'package:cortexmd/src/ui/github/link_repos.dart';
import 'package:cortexmd/src/ui/github/pull_edit_dialog.dart';
import 'package:cortexmd/src/ui/github/review_bar.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/share_sheet.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/spaces/space_dialogs.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _pull = 'octo/notes#21';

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

typedef _Saves = ({
  String name,
  FutureOr<void> Function(BuildContext context, Workspace workspace) open,
  // Typed into its first field.
  String? words,
  // Tapped before it saves.
  String? pick,
  String save,
});

Future<void> _editPull(BuildContext context, Workspace workspace) async {
  final pull = await workspace.backend.github.pull(_pull);
  if (context.mounted) await showEditPull(context, workspace, pull);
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
  (name: 'Edit pull request', open: _editPull, words: 'A clearer title', pick: null, save: 'Save'),
  (
    name: 'Finish your review',
    open: _reviewPage,
    words: 'Two things.',
    pick: 'Finish review',
    save: 'Submit review',
  ),
  (
    name: 'Link repositories',
    open: (context, workspace) => showLinkRepos(context, workspace, localSection),
    words: 'octo/tools',
    pick: null,
    save: 'Link',
  ),
  (name: 'New calendar', open: showNewCalendar, words: 'Work', pick: null, save: 'Make calendar'),
  (name: 'New space', open: showNewSpace, words: 'Marketing', pick: null, save: 'Make space'),
  (
    name: 'Transfer ownership',
    open: (context, workspace) => showTransferSpace(context, workspace, _team),
    words: null,
    pick: 'Grace Hopper',
    save: 'Transfer',
  ),
  (
    name: 'Save to CortexMD',
    open: (context, workspace) =>
        showShareSheet(context, workspace, const IncomingShare(text: 'A line to keep')),
    words: null,
    pick: null,
    save: 'Save as new page',
  ),
];

void main() {
  for (final dialog in _dialogs) {
    testWidgets('${dialog.name}, closed while it saves, leaves what is under it open', (
      tester,
    ) async {
      final held = Completer<void>();
      final fake = FakeBackend(paired: true)
        ..spaceList.add(_team)
        ..pages['space:team'] = {}
        ..members['team'] = [_grace]
        ..changeGate = held;
      fake.github.changeGate = held;
      await pumpShell(tester, backend: fake);
      final shell = tester.element(find.byType(Shell));
      final navigator = Navigator.of(shell);
      unawaited(Future.sync(() => dialog.open(shell, shellWorkspace(tester))));
      await tester.pumpAndSettle();
      if (dialog.pick case final pick?) {
        await tester.tap(find.text(pick));
        await tester.pumpAndSettle();
      }
      final inPanel = find.byType(PanelCard);
      expect(inPanel, findsOneWidget);
      if (dialog.words case final words?) {
        await tester.enterText(
          find.descendant(of: inPanel, matching: find.byType(TextField)).first,
          words,
        );
      }
      await tester.pump();
      final save = find.descendant(
        of: inPanel,
        matching: find.widgetWithText(LabelButton, dialog.save),
      );
      await tester.ensureVisible(save);
      await tester.tap(save);
      await tester.pump();

      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 20));
      expect(inPanel, findsOneWidget, reason: 'still fading out');
      final under = _topPage(navigator);
      expect(under, isNotNull);
      held.complete();
      await tester.pumpAndSettle();
      expect(inPanel, findsNothing);
      expect(_topPage(navigator), same(under));
    });
  }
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
