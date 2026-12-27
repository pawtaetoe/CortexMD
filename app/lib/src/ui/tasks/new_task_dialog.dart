// New task (docs/03 §4, Tasks): a to-do line at the end of today's note, or of a page picked
// from the one the view is filtered to and those opened lately. The dialog stays, saying why,
// if it fails.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../state/workspace.dart';
import '../page/property_fields.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';

// The page the task went to and its title, or null when cancelled.
Future<(String, String)?> showNewTask(BuildContext context, Workspace workspace) =>
    showPanel<(String, String)>(context, (context) => _NewTask(workspace: workspace));

// New task, then says which page it went to, with a way to open it.
Future<void> addTask(BuildContext context, Workspace workspace) async {
  final added = await showNewTask(context, workspace);
  if (added == null) return;
  final (path, title) = added;
  workspace.notices.say(
    'Added the task to $title.',
    actionLabel: 'Open',
    action: () => workspace.openPage(path, title),
  );
}

class _NewTask extends StatefulWidget {
  const _NewTask({required this.workspace});

  final Workspace workspace;

  @override
  State<_NewTask> createState() => _NewTaskState();
}

class _NewTaskState extends State<_NewTask> {
  final _text = TextEditingController();
  // The page the task goes to; null for today's note.
  late String? _page = widget.workspace.tasks.filter.value.page;
  // Picked, so always a real `YYYY-MM-DD`, or '' for no due date.
  var _due = '';
  var _busy = false;
  String? _failure;

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  // Pages to choose from, by path: the filtered one, then those opened lately.
  Map<String, String> get _pages {
    final workspace = widget.workspace;
    final pages = <String, String>{};
    final filtered = workspace.tasks.filter.value.page;
    if (filtered != null) pages[filtered] = workspace.sidebar.titleOf(filtered) ?? 'This page';
    for (final page in workspace.recents.latest(null, count: 8)) {
      pages[page.path] = page.title;
    }
    return pages;
  }

  String get _where => _page == null ? 'Today’s note' : _pages[_page] ?? 'This page';

  Future<void> _add() async {
    final text = _text.text.trim();
    if (text.isEmpty) {
      setState(() => _failure = 'Type the task first.');
      return;
    }
    setState(() {
      _busy = true;
      _failure = null;
    });
    final where = _where;
    try {
      final path = await widget.workspace.tasks.addTask(
        text,
        due: _due.isEmpty ? null : _due,
        page: _page,
      );
      if (!mounted || !panelOpen(context)) return;
      final title = _page == null
          ? widget.workspace.sidebar.titleOf(path) ?? 'today’s note'
          : where;
      Navigator.of(context).pop((path, title));
    } on Object catch (error) {
      final words = 'Couldn’t add the task. ${failureWords(error)}';
      if (mounted && panelOpen(context)) {
        setState(() {
          _busy = false;
          _failure = words;
        });
      } else {
        widget.workspace.notices.error(words);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final pages = _pages;
    return PanelCard(
      label: 'New task',
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading('New task', onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.lg),
            SettingsField(
              controller: _text,
              label: 'Task',
              autofocus: true,
              onSubmitted: (_) => _add(),
            ),
            const SizedBox(height: Space.md),
            SettingsLabel(
              'Due (optional)',
              child: PickerField(
                kind: DateKind.date,
                label: 'Due',
                value: _due,
                empty: 'No due date',
                onChanged: (day) => setState(() => _due = day),
                onCleared: () => setState(() => _due = ''),
              ),
            ),
            const SizedBox(height: Space.md),
            // The page goes below the words where both don't fit on a line.
            Wrap(
              spacing: Space.sm,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Text(
                  'Add to',
                  style: TextStyle(fontSize: Font.ui, color: palette.muted),
                ),
                Builder(
                  builder: (context) => Pressable(
                    label: 'Add to: $_where',
                    onPressed: () => showMenuFrom(context, [
                      MenuEntry(
                        'Today’s note',
                        () => setState(() => _page = null),
                        checked: _page == null,
                      ),
                      if (pages.isNotEmpty) null,
                      for (final MapEntry(key: path, value: title) in pages.entries)
                        MenuEntry(
                          title,
                          () => setState(() => _page = path),
                          checked: path == _page,
                        ),
                    ]),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Flexible(
                          child: Text(
                            _where,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(fontSize: Font.ui, color: palette.text),
                          ),
                        ),
                        Icon(Icons.expand_more, size: 16, color: palette.muted),
                      ],
                    ),
                  ),
                ),
              ],
            ),
            if (_failure != null) FailureLine(_failure!),
            const SizedBox(height: Space.xl),
            PanelFooter(action: 'Add task', onAction: _add, busy: _busy),
          ],
        ),
      ),
    );
  }
}
