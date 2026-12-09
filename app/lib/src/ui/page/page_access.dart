// Keeps an open page's rights current: when the spaces or the trees are read again and the
// page can now be changed, or no longer can (a role changed, a space archived), it shows
// again with the new rights and reason, without reopening. Anything else that reads the
// spaces or trees rebuilds nothing here.
import 'package:flutter/material.dart';

import '../../rust/api/review.dart';
import '../../state/workspace.dart';
import 'read_only_banner.dart';

// What decides how a page shows: the reason it can't change, if any, and its edit access.
typedef PageAccessKey = (String? reason, EditAccess access);

class PageAccess extends StatefulWidget {
  const PageAccess({super.key, required this.workspace, required this.path, required this.page});

  final Workspace workspace;
  final String path;
  // The page, made again when its access changes.
  final Widget Function(PageAccessKey access) page;

  @override
  State<PageAccess> createState() => _PageAccessState();
}

class _PageAccessState extends State<PageAccess> {
  late final Listenable _changes = Listenable.merge([
    widget.workspace.spaces,
    widget.workspace.sidebar.sections,
  ]);
  late PageAccessKey _access = _read();

  PageAccessKey _read() {
    final workspace = widget.workspace;
    final path = widget.path;
    // The vault's own reason shows above every view, not here.
    final reason = workspace.lockedByVault(path) ? null : workspace.readOnlyReason(path);
    return (reason, workspace.backend.pageRights(path).access);
  }

  void _check() {
    final now = _read();
    if (now != _access) setState(() => _access = now);
  }

  @override
  void initState() {
    super.initState();
    _changes.addListener(_check);
  }

  @override
  void dispose() {
    _changes.removeListener(_check);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final page = KeyedSubtree(key: ValueKey(_access), child: widget.page(_access));
    final reason = _access.$1;
    if (reason == null) return page;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ReadOnlyBanner(reason: reason),
        Expanded(child: page),
      ],
    );
  }
}
