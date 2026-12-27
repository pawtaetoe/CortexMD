// Re-running and cancelling a CI run: admin actions, shared by a repository's Actions area and
// the section's CI runs. Cancelling asks first; both say what they did or why they couldn't.
import 'package:flutter/widgets.dart';

import '../../state/run_detail_state.dart';
import '../../state/workspace.dart';
import '../confirm.dart';
import 'admin_view.dart';

// Whether the run `status`/`conclusion` can be re-run (it failed) or cancelled (it is going).
bool canRerun(String? conclusion) => didFail(conclusion);

bool canCancel(String? status) => status == 'in_progress' || status == 'queued';

// Sends the run's failed jobs again; true when GitHub took it.
Future<bool> rerunRun(Workspace workspace, String repo, int id, String? workflow) => adminAct(
  workspace,
  () => workspace.backend.repoAdmin.rerunFailed(repo, id),
  'Re-running the failed jobs of ${workflow ?? 'the run'}.',
);

// Asks, then stops the run; true when GitHub took it.
Future<bool> cancelRun(
  BuildContext context,
  Workspace workspace,
  String repo,
  int id, {
  String? workflow,
  String? branch,
}) async {
  final sure = await confirm(
    context,
    title: 'Cancel ${workflow ?? 'this run'}?',
    body: 'The run on ${branch ?? 'its branch'} stops where it is.',
    action: 'Cancel run',
  );
  if (!sure) return false;
  return adminAct(
    workspace,
    () => workspace.backend.repoAdmin.cancelRun(repo, id),
    'Cancelling ${workflow ?? 'the run'}.',
  );
}
