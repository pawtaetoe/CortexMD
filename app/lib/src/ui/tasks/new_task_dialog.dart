// New task (docs/03 §4, Tasks): a to-do line at the end of today's note, or of a page picked
// from the one the view is filtered to and those opened lately. The dialog stays, saying why,
// if it fails.
import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../core/backend.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../popup.dart';
import '../pressable.dart';
import '../settings/settings_parts.dart';
import '../tokens.dart';

// The page the task went to and its title, or null when cancelled.
Future<(String, String)?> showNewTask(BuildContext context, Workspace workspace) =>
    showPanel<(String, String)>(context, (context) => _NewTask(workspace: workspace));

class _NewTask extends StatefulWidget {
  const _NewTask({required this.workspace});

  final Workspace workspace;

  @override
  State<_NewTask> createState() => _NewTaskState();
}

class _NewTaskState extends State<_NewTask> {
  final _text = TextEditingController();
  final _due = TextEditingController();
  // The page the task goes to; null for today's note.
  late String? _page = widget.workspace.tasks.filter.value.page;
  var _busy = false;
  String? _failure;

  @override
  void dispose() {
    _text.dispose();
    _due.dispose();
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
    final due = _due.text.trim();
    final invalid = text.isEmpty
        ? 'Type the task first.'
        : due.isNotEmpty && !isDay(due)
        ? 'Write the due date as YYYY-MM-DD, like ${todayDay()}.'
        : null;
    if (invalid != null) {
      setState(() => _failure = invalid);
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
        due: due.isEmpty ? null : due,
        page: _page,
      );
      if (!mounted) return;
      final title = _page == null
          ? widget.workspace.sidebar.titleOf(path) ?? 'today’s note'
          : where;
      Navigator.of(context).pop((path, title));
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _busy = false;
          _failure = 'Couldn’t add the task. ${failureWords(error)}';
        });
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
            SettingsField(
              controller: _due,
              label: 'Due (optional)',
              hint: 'YYYY-MM-DD',
              onSubmitted: (_) => _add(),
            ),
            const SizedBox(height: Space.md),
            Row(
              children: [
                Text(
                  'Add to',
                  style: TextStyle(fontSize: Font.ui, color: palette.muted),
                ),
                const SizedBox(width: Space.sm),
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
                        ConstrainedBox(
                          constraints: const BoxConstraints(maxWidth: 220),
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
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                LabelButton('Cancel', onPressed: () => Navigator.of(context).pop()),
                const SizedBox(width: Space.sm),
                LabelButton('Add task', tone: ButtonTone.primary, busy: _busy, onPressed: _add),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
