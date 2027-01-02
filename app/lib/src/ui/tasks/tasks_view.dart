// The Tasks view (docs/03 §4, Tasks): every to-do line with a date, a priority or a tag on
// every open side, from vault-core's index, as a List in sections or a Board in columns by when each is due. A box ticks its line
// in the page; a row opens the page on that line. Each row listens to its own task, so a tick
// redraws that row alone (docs/05 §6).
import 'package:flutter/material.dart';

import '../../state/tasks_state.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/choice_strip.dart';
import '../kit/new_button.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import '../layout.dart';
import 'new_task_dialog.dart';
import 'tasks_listing.dart';

export 'task_row.dart';
export 'tasks_listing.dart';

class TasksView extends StatefulWidget {
  const TasksView({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<TasksView> createState() => _TasksViewState();
}

class _TasksViewState extends State<TasksView> {
  TasksState get _tasks => widget.workspace.tasks;

  @override
  void initState() {
    super.initState();
    _tasks.attach();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _tasks.weekStart = MaterialLocalizations.of(context).firstDayOfWeekIndex;
  }

  @override
  void dispose() {
    _tasks.detach();
    super.dispose();
  }

  Future<void> _newTask() => addTask(context, widget.workspace);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final title = Expanded(
      child: Semantics(
        header: true,
        child: Text(
          'Tasks',
          style: TextStyle(
            fontSize: Font.pageTitle(context),
            fontWeight: FontWeight.w600,
            letterSpacing: -0.5,
            color: palette.text,
          ),
        ),
      ),
    );
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: 'Tasks',
      child: Padding(
        padding: EdgeInsets.fromLTRB(viewSide(context), Space.xl, viewSide(context), 0),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                title,
                NewButton('New task', onPressed: _newTask),
              ],
            ),
            const SizedBox(height: Space.md),
            _Filters(tasks: _tasks),
            ValueListenableBuilder<String?>(
              valueListenable: _tasks.failure,
              builder: (context, failure, _) => failure == null
                  ? SizedBox(height: isPhone(context) ? Space.md : Space.xl)
                  : Padding(
                      padding: const EdgeInsets.symmetric(vertical: Space.sm),
                      child: Semantics(
                        liveRegion: true,
                        child: Text(
                          failure,
                          style: TextStyle(fontSize: Font.ui, color: palette.error),
                        ),
                      ),
                    ),
            ),
            Expanded(
              child: TasksListing(workspace: widget.workspace, onNewTask: _newTask),
            ),
          ],
        ),
      ),
    );
  }
}

String _dueName(DueChoice due) => switch (due) {
  DueChoice.any => 'Any date',
  DueChoice.overdue => 'Overdue',
  DueChoice.today => 'Due today',
  DueChoice.week => 'Due this week',
  DueChoice.none => 'No date',
};

// A menu button in the filter row: an icon, what is chosen, and a chevron.
class _MenuButton extends StatelessWidget {
  const _MenuButton({
    required this.icon,
    required this.words,
    required this.label,
    required this.entries,
  });

  final IconData icon;
  final String words;
  final String label;
  final List<MenuEntry?> Function() entries;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Builder(
      builder: (context) => Pressable(
        label: label,
        onPressed: () => showMenuFrom(context, entries()),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(icon, size: 15, color: palette.muted),
            const SizedBox(width: Space.xs),
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 180),
              child: Text(
                words,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.ui, color: palette.text),
              ),
            ),
            const SizedBox(width: Space.xs),
            Icon(AppIcons.dropdown, size: 16, color: palette.muted),
          ],
        ),
      ),
    );
  }
}

class _Filters extends StatelessWidget {
  const _Filters({required this.tasks});

  final TasksState tasks;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      // The page and tag menus offer what the last read found; a tick changes neither.
      listenable: Listenable.merge([tasks.layout, tasks.filter, tasks.shown]),
      builder: (context, _) {
        final chosen = tasks.filter.value;
        final shown = tasks.shown.value;
        final pages = shown is TasksLoaded ? shown.pages : const <String, String>{};
        final tags = shown is TasksLoaded ? shown.tags : const <String>[];
        final page = chosen.page;
        final tag = chosen.tag;
        final phone = isPhone(context);
        final strips = [
          ChoiceStrip<TasksLayout>(
            label: 'Show as',
            values: TasksLayout.values,
            nameOf: (each) => each == TasksLayout.list ? 'List' : 'Board',
            chosen: tasks.layout.value,
            onChosen: tasks.showLayout,
            fills: phone,
          ),
          ChoiceStrip<TaskStatusChoice>(
            label: 'Which tasks',
            values: TaskStatusChoice.values,
            nameOf: (each) => switch (each) {
              TaskStatusChoice.open => 'To do',
              TaskStatusChoice.done => 'Done',
              TaskStatusChoice.all => 'All',
            },
            chosen: chosen.status,
            onChosen: (status) => tasks.narrow(chosen.copyWith(status: status)),
            fills: phone,
          ),
        ];
        final menus = [
          _MenuButton(
            icon: AppIcons.dueDate,
            words: _dueName(chosen.due),
            label: 'Due: ${_dueName(chosen.due)}',
            entries: () => [
              for (final due in DueChoice.values)
                MenuEntry(
                  _dueName(due),
                  () => tasks.narrow(chosen.copyWith(due: due)),
                  checked: due == chosen.due,
                ),
            ],
          ),
          _MenuButton(
            icon: AppIcons.page,
            words: page == null ? 'Any page' : pages[page] ?? page,
            label: page == null ? 'Filter by page' : 'Page: ${pages[page] ?? page}',
            entries: () => [
              MenuEntry(
                'Any page',
                () => tasks.narrow(chosen.copyWith(page: () => null)),
                checked: page == null,
              ),
              for (final MapEntry(key: path, value: title) in pages.entries)
                MenuEntry(
                  title,
                  () => tasks.narrow(chosen.copyWith(page: () => path)),
                  checked: path == page,
                ),
            ],
          ),
          if (tags.isNotEmpty || tag != null)
            _MenuButton(
              icon: AppIcons.tag,
              words: tag == null ? 'Any tag' : '#$tag',
              label: tag == null ? 'Filter by tag' : 'Tag: $tag',
              entries: () => [
                MenuEntry(
                  'Any tag',
                  () => tasks.narrow(chosen.copyWith(tag: () => null)),
                  checked: tag == null,
                ),
                for (final each in tags)
                  MenuEntry(
                    '#$each',
                    () => tasks.narrow(chosen.copyWith(tag: () => each)),
                    checked: each == tag,
                  ),
              ],
            ),
        ];
        Widget wrapped(List<Widget> children) => Wrap(
          // Closer on a phone, so the three menus keep to one line.
          spacing: phone ? Space.xs : Space.md,
          runSpacing: Space.sm,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: children,
        );
        // The menus sit at the right edge, on a line of their own where both don't fit.
        if (!phone) {
          return Wrap(
            alignment: WrapAlignment.spaceBetween,
            spacing: Space.md,
            runSpacing: Space.sm,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [wrapped(strips), wrapped(menus)],
          );
        }
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _SharedRow(strips: strips),
            const SizedBox(height: Space.sm),
            wrapped(menus),
          ],
        );
      },
    );
  }
}

// Strips side by side across the whole width, each choice given the same extra room; one under
// the other where their names don't fit on one line.
class _SharedRow extends StatelessWidget {
  const _SharedRow({required this.strips});

  final List<ChoiceStrip<Object>> strips;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final least = [for (final strip in strips) strip.leastWidth(context)];
      final gaps = Space.md * (strips.length - 1);
      final spare = box.maxWidth - least.fold(gaps, (sum, width) => sum + width);
      if (spare < 0) {
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Space.sm,
          children: strips,
        );
      }
      final choices = strips.fold(0, (sum, strip) => sum + strip.values.length);
      return Row(
        spacing: Space.md,
        children: [
          for (final (index, strip) in strips.indexed)
            SizedBox(width: least[index] + spare * strip.values.length / choices, child: strip),
        ],
      );
    },
  );
}
