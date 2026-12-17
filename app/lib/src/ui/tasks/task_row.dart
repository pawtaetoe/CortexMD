import 'package:flutter/material.dart';

import '../../calendar/calendar_dates.dart';
import '../../rust/api/tasks.dart';
import '../../state/page_paths.dart';
import '../../state/tabs_state.dart';
import '../../state/workspace.dart';
import '../kit/app_checkbox.dart';
import '../keys.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';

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
        const SizedBox(height: Space.xxs),
        Wrap(
          spacing: Space.md,
          runSpacing: Space.xxs,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: details,
        ),
      ],
    );
    final row = Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        AppCheckbox(
          value: task.done,
          edge: overdue ? palette.error : palette.faint,
          label: task.done ? 'Done: ${task.text}' : 'To do: ${task.text}',
          onChanged: onTick,
        ),
        Expanded(
          child: Pressable(
            onPressed: () => onOpen(clickIntent()),
            onMiddleClick: () => onOpen(clickIntent(middle: true)),
            label: 'Open ${task.title} at this task',
            padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.tight),
            child: words,
          ),
        ),
      ],
    );
    if (!card) return row;
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.sm),
      child: Container(
        padding: const EdgeInsets.fromLTRB(Space.xxs, Space.xs, Space.xs, Space.xs),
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
