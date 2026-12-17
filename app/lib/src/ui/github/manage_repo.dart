// Manage: opens the admin view for the one repository, or asks which of several.
import 'package:flutter/widgets.dart';

import '../../state/workspace.dart';
import '../kit/popup.dart';

void manageRepo(BuildContext anchor, Workspace workspace, List<String> repos) {
  if (repos.length == 1) {
    workspace.openAdmin(repos.single);
    return;
  }
  showMenuFrom(anchor, [
    for (final repo in repos) MenuEntry(repo, () => workspace.openAdmin(repo)),
  ]);
}
