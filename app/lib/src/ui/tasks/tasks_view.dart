// The Tasks view (docs/03 §4, Tasks): every to-do line on every open side, from vault-core's
// index, as a List in sections or a Board in columns by when each is due. A box ticks its line
// in the page; a row opens the page on that line. Each row listens to its own task, so a tick
// redraws that row alone (docs/05 §6).
import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../rust/api/tasks.dart';
import '../../state/page_paths.dart';
import '../../state/tabs_state.dart';
import '../../state/tasks_state.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../choice_strip.dart';
import '../keys.dart';
import '../layout.dart';
import '../list_motion.dart';
import '../motion.dart';
import '../popup.dart';
import '../pressable.dart';
import '../tokens.dart';
import 'new_task_dialog.dart';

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

  Future<void> _newTask() async {
    final added = await showNewTask(context, widget.workspace);
    if (added == null || !mounted) return;
    final (path, title) = added;
    widget.workspace.notices.say(
      'Added the task to $title.',
      actionLabel: 'Open',
      action: () => widget.workspace.openPage(path, title),
    );
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final phone = isPhone(context);
    final title = Expanded(
      child: Semantics(
        header: true,
        child: Text(
          'Tasks',
          style: TextStyle(
            fontSize: phone ? 22 : 26,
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
                LabelButton('New task', tone: ButtonTone.primary, onPressed: _newTask),
              ],
            ),
            const SizedBox(height: Space.md),
            _Filters(tasks: _tasks),
            ValueListenableBuilder<String?>(
              valueListenable: _tasks.failure,
              builder: (context, failure, _) => failure == null
                  ? const SizedBox(height: Space.md)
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

String _groupName(TaskGroup group) => switch (group) {
  TaskGroup.overdue => 'Overdue',
  TaskGroup.today => 'Today',
  TaskGroup.week => 'This week',
  TaskGroup.later => 'Later',
  TaskGroup.none => 'No date',
  TaskGroup.done => 'Done',
};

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
            Icon(Icons.expand_more, size: 16, color: palette.muted),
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
      // Wraps to more lines on a phone.
      builder: (context, _) {
        final chosen = tasks.filter.value;
        final shown = tasks.shown.value;
        final pages = shown is TasksLoaded ? shown.pages : const <String, String>{};
        final tags = shown is TasksLoaded ? shown.tags : const <String>[];
        final page = chosen.page;
        final tag = chosen.tag;
        return Wrap(
          spacing: Space.md,
          runSpacing: Space.sm,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            ChoiceStrip<TasksLayout>(
              label: 'Show as',
              values: TasksLayout.values,
              nameOf: (each) => each == TasksLayout.list ? 'List' : 'Board',
              chosen: tasks.layout.value,
              onChosen: tasks.showLayout,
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
            ),
            _MenuButton(
              icon: Icons.event_outlined,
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
              icon: Icons.description_outlined,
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
                icon: Icons.sell_outlined,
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
          ],
        );
      },
    );
  }
}

// The List or the Board, or why neither shows.
class TasksListing extends StatelessWidget {
  const TasksListing({super.key, required this.workspace, required this.onNewTask});

  final Workspace workspace;
  final VoidCallback onNewTask;

  @override
  Widget build(BuildContext context) {
    final tasks = workspace.tasks;
    return ListenableBuilder(
      listenable: Listenable.merge([tasks.shown, tasks.layout]),
      builder: (context, _) {
        final shown = tasks.shown.value;
        final layout = tasks.layout.value;
        final filter = tasks.filter.value;
        final Widget child = switch (shown) {
          TasksReading() => const _Skeleton(),
          TasksFailed(:final words) => _Empty(
            words: 'Couldn’t read the tasks. $words',
            action: 'Try again',
            onAction: tasks.reload,
          ),
          TasksLoaded() when shown.isEmpty && filter.narrowed => _Empty(
            words: 'No tasks match these filters.',
            action: 'Show all tasks',
            onAction: () => tasks.narrow(TasksFilter(status: filter.status)),
          ),
          TasksLoaded() when shown.isEmpty && filter.status == TaskStatusChoice.done => _Empty(
            words: 'Nothing ticked off yet. Tasks you finish show here.',
            action: 'Show tasks to do',
            onAction: () => tasks.narrow(const TasksFilter()),
          ),
          TasksLoaded() when shown.isEmpty => _Empty(
            words:
                'Tasks are to-do lines in your pages. Type [] and a space at the start of a '
                'line to make one, and it shows up here.',
            action: 'New task',
            onAction: onNewTask,
          ),
          TasksLoaded() =>
            layout == TasksLayout.list
                ? _List(workspace: workspace, loaded: shown)
                : _Board(workspace: workspace, loaded: shown),
        };
        return AnimatedSwitcher(
          duration: Motion.switchFor(context),
          switchInCurve: Motion.curve,
          switchOutCurve: Motion.curve,
          child: KeyedSubtree(
            key: ValueKey((shown.runtimeType, layout, shown is TasksLoaded && shown.isEmpty)),
            child: child,
          ),
        );
      },
    );
  }
}

// The List: a section per group, its heading then its rows, read as they scroll in.
class _List extends StatelessWidget {
  const _List({required this.workspace, required this.loaded});

  final Workspace workspace;
  final TasksLoaded loaded;

  @override
  Widget build(BuildContext context) {
    final items = <Object>[
      for (final MapEntry(key: group, value: keys) in loaded.groups.entries)
        if (keys.isNotEmpty) ...[(group, keys.length), ...keys],
    ];
    return ListView.builder(
      padding: const EdgeInsets.only(bottom: Space.xxl),
      itemCount: items.length + (loaded.more ? 1 : 0),
      itemBuilder: (context, at) {
        if (at == items.length) return const _MoreLine();
        final item = items[at];
        return switch (item) {
          (final TaskGroup group, final int count) => _GroupHeading(
            group: group,
            count: count,
            first: at == 0,
          ),
          final String key => TaskRow(key: ValueKey(key), workspace: workspace, rowKey: key),
          _ => const SizedBox.shrink(),
        };
      },
    );
  }
}

class _MoreLine extends StatelessWidget {
  const _MoreLine();

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.all(Space.md),
    child: Text(
      'Showing the first 2,000 tasks. Filter by page, tag or date to see the rest.',
      style: TextStyle(fontSize: Font.small, color: Palette.of(context).muted),
    ),
  );
}

Color _groupColour(Palette palette, TaskGroup group) => switch (group) {
  TaskGroup.overdue => palette.error,
  TaskGroup.today => palette.accent,
  _ => palette.muted,
};

class _GroupHeading extends StatelessWidget {
  const _GroupHeading({required this.group, required this.count, required this.first});

  final TaskGroup group;
  final int count;
  final bool first;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Padding(
      padding: EdgeInsets.fromLTRB(Space.xs, first ? 0 : Space.lg, Space.xs, Space.xs),
      child: Semantics(
        header: true,
        label: '${_groupName(group)}, $count',
        child: ExcludeSemantics(
          child: Row(
            children: [
              Text(
                _groupName(group),
                style: TextStyle(
                  fontSize: Font.ui,
                  fontWeight: FontWeight.w600,
                  color: group == TaskGroup.overdue || group == TaskGroup.today
                      ? _groupColour(palette, group)
                      : palette.text,
                ),
              ),
              const SizedBox(width: Space.sm),
              Text(
                '$count',
                style: TextStyle(fontSize: Font.small, color: palette.faint),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

// The Board: a column per group the filters allow, each read as it scrolls. A card that
// changes column fades in there; one that shifts in its column slides.
class _Board extends StatefulWidget {
  const _Board({required this.workspace, required this.loaded});

  final Workspace workspace;
  final TasksLoaded loaded;

  @override
  State<_Board> createState() => _BoardState();
}

class _BoardState extends State<_Board> {
  static const _width = 280.0;

  final _motion = ListMotion();

  Workspace get workspace => widget.workspace;
  TasksLoaded get loaded => widget.loaded;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final columns = workspace.tasks.columns();
    _motion.update({for (final group in columns) group.name: loaded.groups[group]!});
    return ListView(
      scrollDirection: Axis.horizontal,
      padding: const EdgeInsets.only(bottom: Space.lg),
      children: [
        for (final group in columns)
          Container(
            key: ValueKey(group),
            width: _width,
            margin: const EdgeInsets.only(right: Space.md),
            padding: const EdgeInsets.all(Space.sm),
            decoration: BoxDecoration(
              color: palette.codeFill,
              borderRadius: BorderRadius.circular(Space.radius + 2),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _GroupHeading(group: group, count: loaded.groups[group]!.length, first: true),
                const SizedBox(height: Space.xs),
                Expanded(
                  child: ListView.builder(
                    itemCount: loaded.groups[group]!.length,
                    itemBuilder: (context, at) {
                      final key = loaded.groups[group]![at];
                      return MotionItem(
                        key: ValueKey(key),
                        motion: _motion,
                        list: group.name,
                        id: key,
                        child: TaskRow(workspace: workspace, rowKey: key, card: true),
                      );
                    },
                  ),
                ),
              ],
            ),
          ),
      ],
    );
  }
}

String _dayWords(BuildContext context, String day, String today) {
  if (day == today) return 'Today';
  if (day == addDays(today, 1)) return 'Tomorrow';
  if (day == addDays(today, -1)) return 'Yesterday';
  return MaterialLocalizations.of(context).formatMediumDate(dayToUtc(day));
}

// A task: its box, its words, and its page, due day and priority under them. A List row
// or a Board card; it listens to its own task alone.
class TaskRow extends StatelessWidget {
  const TaskRow({super.key, required this.workspace, required this.rowKey, this.card = false});

  final Workspace workspace;
  final String rowKey;
  final bool card;

  @override
  Widget build(BuildContext context) {
    final tasks = workspace.tasks;
    return ValueListenableBuilder<TaskItem>(
      valueListenable: tasks.row(rowKey),
      builder: (context, task, _) => _TaskBody(
        task: task,
        card: card,
        side: _sideName(task.path),
        overdue: !task.done && task.due != null && task.due!.compareTo(tasks.today) < 0,
        today: tasks.today,
        onTick: (done) => tasks.tick(rowKey, done),
        onOpen: (where) => workspace.openTask(task, where),
      ),
    );
  }

  // The side a task's page is on, while more than one shows.
  String? _sideName(String path) {
    final sections = workspace.sidebar.sections.value;
    if (sections.length < 2) return null;
    return workspace.sidebar.section(sideOf(path))?.name;
  }
}

class _TaskBody extends StatelessWidget {
  const _TaskBody({
    required this.task,
    required this.card,
    required this.side,
    required this.overdue,
    required this.today,
    required this.onTick,
    required this.onOpen,
  });

  final TaskItem task;
  final bool card;
  final String? side;
  final bool overdue;
  final String today;
  final ValueChanged<bool> onTick;
  final ValueChanged<OpenIn> onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final meta = TextStyle(fontSize: Font.small, color: palette.muted);
    final due = task.due;
    final details = <Widget>[
      Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (task.icon != null) ...[
            Text(task.icon!, style: const TextStyle(fontSize: Font.small)),
            const SizedBox(width: 3),
          ],
          Flexible(
            child: Text(task.title, maxLines: 1, overflow: TextOverflow.ellipsis, style: meta),
          ),
          if (side != null) ...[
            const SizedBox(width: Space.xs),
            Text(side!, style: meta.copyWith(color: palette.faint)),
          ],
        ],
      ),
      if (due != null)
        Text(
          overdue ? 'Due ${_dayWords(context, due, today)}' : _dayWords(context, due, today),
          style: meta.copyWith(color: overdue ? palette.error : palette.muted),
        ),
      if (task.scheduled != null)
        Text('Scheduled ${_dayWords(context, task.scheduled!, today)}', style: meta),
      if (task.start != null && task.start!.compareTo(today) > 0)
        Text('Starts ${_dayWords(context, task.start!, today)}', style: meta),
      if (task.priority != null) _PriorityMark(priority: task.priority!),
    ];
    final words = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          task.text,
          maxLines: card ? 4 : 2,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(
            fontSize: Font.ui + 1,
            height: 1.35,
            color: task.done ? palette.faint : palette.text,
            decoration: task.done ? TextDecoration.lineThrough : null,
            decorationColor: palette.faint,
          ),
        ),
        const SizedBox(height: 2),
        Wrap(
          spacing: Space.md,
          runSpacing: 2,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: details,
        ),
      ],
    );
    final row = Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Checkbox(
          value: task.done,
          visualDensity: VisualDensity.compact,
          activeColor: palette.accentFill,
          side: BorderSide(color: overdue ? palette.error : palette.faint, width: 1.5),
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(4)),
          semanticLabel: task.done ? 'Done: ${task.text}' : 'To do: ${task.text}',
          onChanged: (done) => onTick(done ?? false),
        ),
        Expanded(
          child: Pressable(
            onPressed: () => onOpen(clickIntent()),
            onMiddleClick: () => onOpen(clickIntent(middle: true)),
            label: 'Open ${task.title} at this task',
            padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: 6),
            child: words,
          ),
        ),
      ],
    );
    if (!card) return row;
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.sm),
      child: Container(
        padding: const EdgeInsets.fromLTRB(2, Space.xs, Space.xs, Space.xs),
        decoration: BoxDecoration(
          color: palette.raised,
          borderRadius: BorderRadius.circular(Space.radius),
          border: Border.all(color: palette.border),
        ),
        child: row,
      ),
    );
  }
}

class _PriorityMark extends StatelessWidget {
  const _PriorityMark({required this.priority});

  final String priority;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final (IconData icon, Color colour) = switch (priority) {
      'highest' => (Icons.keyboard_double_arrow_up, Hue.rose600),
      'high' => (Icons.keyboard_arrow_up, Hue.amber600),
      'medium' => (Icons.drag_handle, palette.accent),
      'low' => (Icons.keyboard_arrow_down, palette.muted),
      _ => (Icons.keyboard_double_arrow_down, palette.faint),
    };
    final name = '${priority[0].toUpperCase()}${priority.substring(1)} priority';
    return Semantics(
      label: name,
      child: ExcludeSemantics(
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(icon, size: 14, color: colour),
            Text(
              name,
              style: TextStyle(fontSize: Font.small, color: palette.muted),
            ),
          ],
        ),
      ),
    );
  }
}

// Grey bars where the tasks will be, while they are read.
class _Skeleton extends StatelessWidget {
  const _Skeleton();

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      label: 'Reading tasks',
      child: Column(
        children: [
          for (var at = 0; at < 6; at++)
            Container(
              height: 18,
              margin: const EdgeInsets.symmetric(vertical: 11),
              decoration: BoxDecoration(
                color: palette.codeFill,
                borderRadius: BorderRadius.circular(Space.radiusSm),
              ),
            ),
        ],
      ),
    );
  }
}

class _Empty extends StatelessWidget {
  const _Empty({required this.words, required this.action, required this.onAction});

  final String words;
  final String action;
  final VoidCallback onAction;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Align(
      alignment: const Alignment(0, -0.5),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(Icons.check_circle_outline, size: 28, color: palette.faint),
          const SizedBox(height: Space.md),
          ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 420),
            child: Text(
              words,
              textAlign: TextAlign.center,
              style: TextStyle(fontSize: Font.body, height: 1.5, color: palette.muted),
            ),
          ),
          const SizedBox(height: Space.lg),
          LabelButton(action, onPressed: onAction),
        ],
      ),
    );
  }
}
