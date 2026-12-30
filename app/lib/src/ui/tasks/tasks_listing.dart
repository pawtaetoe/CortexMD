import 'package:flutter/material.dart';

import '../../state/tasks_state.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/list_motion.dart';
import '../kit/motion.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import 'task_row.dart';

String _groupName(TaskGroup group) => switch (group) {
  TaskGroup.overdue => 'Overdue',
  TaskGroup.today => 'Today',
  TaskGroup.week => 'This week',
  TaskGroup.later => 'Later',
  TaskGroup.none => 'No date',
  TaskGroup.done => 'Done',
};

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
          TasksReading() => const Skeleton(label: 'Reading tasks'),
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
                'Tasks are to-do lines in your pages. Start a line with a checkbox, from the / '
                'menu or by typing [ ] and a space, and it shows up here.',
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
  TaskGroup.today => palette.accentText,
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
                style: TextStyle(fontSize: Font.small, color: palette.muted),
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
              borderRadius: BorderRadius.circular(Space.radiusLg),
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
      child: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(AppIcons.tasks, size: 28, color: palette.faint),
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
      ),
    );
  }
}
