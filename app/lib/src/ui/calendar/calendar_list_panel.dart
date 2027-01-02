// The calendar list (docs/06 §10): a panel left of the Calendar on a computer, a sheet from
// its toolbar on a phone. My events first, then each side's calendars. A row is a coloured
// check that shows or hides the calendar, its name and a ⋯ menu; the list ends with New
// calendar. Hiding is this device's, so nothing is written to the notes.
import 'package:flutter/material.dart';

import '../../rust/api/views.dart';
import '../../state/calendar_list.dart';
import '../../state/page_actions.dart';
import '../../state/page_paths.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../layout.dart';
import '../kit/motion.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../share/share_dialog.dart';
import '../spaces/space_dialogs.dart';
import '../kit/tokens.dart';
import 'calendar_activity.dart';
import 'calendar_dialogs.dart';

const _checkSize = 18.0;

class CalendarListPanel extends StatelessWidget {
  const CalendarListPanel({super.key, required this.workspace});

  final Workspace workspace;

  // Room for a calendar's name at the reader's text size.
  static double widthOf(BuildContext context) => MediaQuery.textScalerOf(context).scale(232);

  @override
  Widget build(BuildContext context) => SizedBox(
    width: widthOf(context),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const _Heading(),
        const SizedBox(height: Space.sm),
        Expanded(
          child: SingleChildScrollView(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                CalendarRows(workspace: workspace),
                _NewCalendarRow(onPressed: () => _newCalendar(context, workspace)),
              ],
            ),
          ),
        ),
      ],
    ),
  );
}

// The sheet a phone opens from the Calendar's toolbar.
Future<void> showCalendarSheet(BuildContext context, Workspace workspace) =>
    showSheet<void>(context, (sheet) => _CalendarSheet(workspace: workspace));

class _CalendarSheet extends StatelessWidget {
  const _CalendarSheet({required this.workspace});

  final Workspace workspace;

  @override
  Widget build(BuildContext context) => Semantics(
    scopesRoute: true,
    explicitChildNodes: true,
    label: 'Calendars',
    child: SafeArea(
      child: Padding(
        padding: const EdgeInsets.fromLTRB(Space.lg, Space.md, Space.lg, Space.lg),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading('Calendars'),
            const SizedBox(height: Space.sm),
            Flexible(
              child: SingleChildScrollView(
                child: CalendarRows(
                  workspace: workspace,
                  onLeave: () => Navigator.of(context).pop(),
                ),
              ),
            ),
            const SizedBox(height: Space.md),
            LabelButton('New calendar', onPressed: () => _newCalendar(context, workspace)),
          ],
        ),
      ),
    ),
  );
}

Future<void> _newCalendar(BuildContext context, Workspace workspace) async {
  final path = await showNewCalendar(context, workspace);
  if (path != null) {
    workspace.notices.say('Made the calendar ${workspace.calendar.list.titleOf(path)}.');
  }
}

// The list's last row, its + in the checks' column.
class _NewCalendarRow extends StatelessWidget {
  const _NewCalendarRow({required this.onPressed});

  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Pressable(
      onPressed: onPressed,
      child: Row(
        children: [
          Icon(AppIcons.add, size: _checkSize, color: palette.muted),
          const SizedBox(width: Space.sm),
          Expanded(
            child: Text(
              'New calendar',
              style: TextStyle(fontSize: Font.ui, color: palette.muted),
            ),
          ),
        ],
      ),
    );
  }
}

class _Heading extends StatelessWidget {
  const _Heading();

  @override
  Widget build(BuildContext context) => Semantics(
    header: true,
    child: Padding(
      // Over the rows' checks, which their own padding sets in.
      padding: const EdgeInsets.symmetric(horizontal: Space.sm),
      child: Text(
        'Calendars',
        style: TextStyle(
          fontSize: Font.heading,
          fontWeight: FontWeight.w600,
          color: Palette.of(context).text,
        ),
      ),
    ),
  );
}

// My events, then the calendars grouped by the side they live on, in the sidebar's order.
class CalendarRows extends StatelessWidget {
  const CalendarRows({super.key, required this.workspace, this.onLeave});

  final Workspace workspace;
  // Runs before a row's menu opens another tab, so a sheet closes first.
  final VoidCallback? onLeave;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final list = workspace.calendar.list;
    final sidebar = workspace.sidebar;
    return ListenableBuilder(
      listenable: Listenable.merge([list.changes, sidebar.sections, list.failure]),
      builder: (context, _) {
        final bySide = <String, List<CalendarInfo>>{};
        for (final each in list.calendars.value) {
          (bySide[each.side] ??= []).add(each);
        }
        final sides = [
          for (final section in sidebar.sections.value)
            if (bySide.containsKey(section.id)) section.id,
          for (final side in bySide.keys)
            if (sidebar.section(side) == null) side,
        ];
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _CalendarRow(
              workspace: workspace,
              keyOf: CalendarList.myEvents,
              title: 'My events',
              tone: palette.calendarTone(CalendarColours.stone),
              menu: (context) => [
                MenuEntry(
                  'Open on its own',
                  () => _openOnly(workspace, CalendarList.myEvents, onLeave),
                ),
              ],
            ),
            for (final side in sides) ...[
              _SideHeading(sidebar.section(side)?.name ?? side),
              for (final each in bySide[side]!)
                _CalendarRow(
                  workspace: workspace,
                  keyOf: each.path,
                  title: each.title,
                  tone: palette.calendarTone(each.color),
                  shared: each.shared,
                  menu: (context) => _menu(context, workspace, each, onLeave),
                ),
            ],
            if (list.calendars.value.isEmpty && list.failure.value == null)
              Padding(
                padding: const EdgeInsets.fromLTRB(Space.sm, Space.md, Space.sm, Space.sm),
                child: Text(
                  'Calendars you make, and ones shared with you, show here.',
                  style: TextStyle(fontSize: Font.small, height: 1.4, color: palette.muted),
                ),
              ),
            if (list.failure.value case final failure?)
              Padding(
                padding: const EdgeInsets.only(top: Space.md, left: Space.sm, right: Space.sm),
                child: Semantics(
                  liveRegion: true,
                  child: Text(
                    failure,
                    style: TextStyle(fontSize: Font.small, height: 1.4, color: palette.error),
                  ),
                ),
              ),
          ],
        );
      },
    );
  }
}

void _openOnly(Workspace workspace, String key, VoidCallback? leave) {
  leave?.call();
  workspace.openCalendarOnly(key);
}

class _SideHeading extends StatelessWidget {
  const _SideHeading(this.name);

  final String name;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(Space.sm, Space.lg, Space.sm, Space.xs),
    child: Semantics(
      header: true,
      child: Text(
        name,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(
          fontSize: Font.small,
          fontWeight: FontWeight.w600,
          color: Palette.of(context).muted,
        ),
      ),
    ),
  );
}

// One calendar: a check in its colour (ticked while shown, an outline while hidden), its name
// and sharing mark, then the ⋯ menu. The row is the check, so its whole width toggles.
class _CalendarRow extends StatelessWidget {
  const _CalendarRow({
    required this.workspace,
    required this.keyOf,
    required this.title,
    required this.tone,
    required this.menu,
    this.shared = false,
  });

  final Workspace workspace;
  final String keyOf;
  final String title;
  final CalendarTone tone;
  final bool shared;
  final List<MenuItem?> Function(BuildContext context) menu;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final list = workspace.calendar.list;
    final shown = list.isShown(keyOf);
    final ink = shown ? palette.text : palette.faint;
    return ConstrainedBox(
      constraints: BoxConstraints(minHeight: isTouch(context) ? touchTarget : 32),
      child: Row(
        children: [
          Expanded(
            child: Semantics(
              checked: shown,
              child: Pressable(
                onPressed: () => list.toggle(keyOf),
                label: title,
                padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.tight),
                child: Row(
                  children: [
                    _Check(tone: tone, shown: shown),
                    const SizedBox(width: Space.sm),
                    Expanded(
                      child: Text(
                        title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(fontSize: Font.ui, color: ink),
                      ),
                    ),
                    if (shared) ...[
                      const SizedBox(width: Space.sm),
                      Tooltip(
                        message: 'Shared',
                        excludeFromSemantics: true,
                        child: Icon(AppIcons.sharedCalendar, size: 15, color: palette.faint),
                      ),
                    ],
                  ],
                ),
              ),
            ),
          ),
          Builder(
            builder: (button) => Pressable(
              onPressed: () => showMenuFrom(button, menu(button)),
              label: 'Calendar options for $title',
              padding: const EdgeInsets.all(Space.tight),
              child: Icon(AppIcons.more, size: 16, color: palette.muted),
            ),
          ),
        ],
      ),
    );
  }
}

class _Check extends StatelessWidget {
  const _Check({required this.tone, required this.shown});

  final CalendarTone tone;
  final bool shown;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return AnimatedContainer(
      duration: Motion.colourFor(context),
      curve: Motion.curve,
      width: _checkSize,
      height: _checkSize,
      decoration: BoxDecoration(
        color: shown ? tone.bar : tone.bar.withAlpha(0),
        borderRadius: BorderRadius.circular(Space.radiusMark),
        border: Border.all(color: tone.bar, width: 1.5),
      ),
      // The tick says it is shown, so colour isn't the only cue.
      child: AnimatedOpacity(
        duration: Motion.colourFor(context),
        opacity: shown ? 1 : 0,
        child: Icon(AppIcons.chosen, size: 13, color: palette.page),
      ),
    );
  }
}

// A calendar's ⋯ menu: open it alone, share it, its activity, its colour and name. What the
// user can't do shows greyed out, with why under Share.
List<MenuItem?> _menu(
  BuildContext context,
  Workspace workspace,
  CalendarInfo info,
  VoidCallback? leave,
) {
  final edits = info.level == CalendarLevel.owner || info.level == CalendarLevel.edit;
  return [
    MenuEntry('Open on its own', () => _openOnly(workspace, info.path, leave)),
    _shareEntry(context, workspace, info),
    MenuEntry('Activity', () => showCalendarActivity(context, workspace, info)),
    null,
    MenuEntry('Colour', () => showCalendarColour(context, workspace, info), enabled: edits),
    MenuEntry(
      'Rename',
      () => workspace.renamePage(info.path),
      enabled: workspace.writable(info.path) && !isSharedRoot(info.path),
    ),
  ];
}

// Share… as the page menu has it: the Share dialog for Server, the members for a space, and
// for the rest why it can't be.
MenuEntry _shareEntry(BuildContext context, Workspace workspace, CalendarInfo info) {
  final side = info.side;
  if (side == 'server') {
    return MenuEntry('Share…', () => showShareDialog(context, workspace, info.path));
  }
  final space = side.startsWith('space:') ? workspace.spaceOf(side) : null;
  if (space != null) {
    return MenuEntry(
      'Share…',
      () => showMembers(context, workspace, space),
      hint: 'A space’s calendars are shared with its members.',
    );
  }
  return MenuEntry(
    'Share…',
    () {},
    enabled: false,
    hint: side == 'local'
        ? 'It can’t be shared until it’s moved to Server.'
        : 'It’s shared with you, so you can’t change who has it.',
  );
}
