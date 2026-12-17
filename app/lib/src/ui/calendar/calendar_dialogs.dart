// The calendar list's two small dialogs and the swatch row they share: New calendar (a name,
// a colour and the side it lives on) and a calendar's Colour.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/views.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/menu_button.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';

String colourName(String name) => '${name[0].toUpperCase()}${name.substring(1)}';

// The eight swatches in a row, the chosen one ticked; each is a Tab stop.
class SwatchRow extends StatelessWidget {
  const SwatchRow({super.key, required this.chosen, required this.onChosen});

  final String? chosen;
  final ValueChanged<String> onChosen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Wrap(
      spacing: Space.xs,
      runSpacing: Space.xs,
      children: [
        for (final name in CalendarColours.names)
          Pressable(
            onPressed: () => onChosen(name),
            label: colourName(name),
            selected: name == chosen,
            padding: const EdgeInsets.all(Space.xs),
            child: Container(
              width: 24,
              height: 24,
              decoration: BoxDecoration(
                color: palette.calendarTone(name).bar,
                shape: BoxShape.circle,
              ),
              // The tick says which, so colour isn't the only cue.
              child: name == chosen ? Icon(Icons.check, size: 16, color: palette.page) : null,
            ),
          ),
      ],
    );
  }
}

// A calendar's colour: picking a swatch sets it and closes.
Future<void> showCalendarColour(BuildContext context, Workspace workspace, CalendarInfo calendar) =>
    showPanel<void>(
      context,
      (context) => PanelCard(
        label: 'Colour of ${calendar.title}',
        width: 360,
        child: Padding(
          padding: const EdgeInsets.all(Space.xl),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              PanelHeading('Colour', onClose: () => Navigator.of(context).pop()),
              const SizedBox(height: Space.xs),
              Text(
                calendar.title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: Font.small, color: Palette.of(context).muted),
              ),
              const SizedBox(height: Space.lg),
              SwatchRow(
                chosen: calendar.color,
                onChosen: (name) {
                  Navigator.of(context).pop();
                  workspace.setCalendarColour(calendar, name);
                },
              ),
            ],
          ),
        ),
      ),
    );

// New calendar; the new calendar's path, or null when cancelled.
Future<String?> showNewCalendar(BuildContext context, Workspace workspace) =>
    showPanel<String>(context, (context) => _NewCalendar(workspace: workspace));

class _NewCalendar extends StatefulWidget {
  const _NewCalendar({required this.workspace});

  final Workspace workspace;

  @override
  State<_NewCalendar> createState() => _NewCalendarState();
}

class _NewCalendarState extends State<_NewCalendar> {
  final _name = TextEditingController();
  late String _colour = _unusedColour();
  late String _side = widget.workspace.defaultSide;
  var _busy = false;
  String? _failure;

  // The first swatch no calendar has, so a new one stands out; blue when all are taken.
  String _unusedColour() {
    final taken = {for (final each in widget.workspace.calendar.list.calendars.value) each.color};
    return CalendarColours.names.firstWhere((name) => !taken.contains(name), orElse: () => 'blue');
  }

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _create() async {
    final name = _name.text.trim();
    if (name.isEmpty) {
      setState(() => _failure = 'Give the calendar a name.');
      return;
    }
    setState(() {
      _busy = true;
      _failure = null;
    });
    try {
      final path = await widget.workspace.calendar.list.create(
        title: name,
        color: _colour,
        side: _side,
      );
      if (mounted) Navigator.of(context).pop(path);
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _busy = false;
          _failure = 'Couldn’t make the calendar. ${failureWords(error)}';
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final sidebar = widget.workspace.sidebar;
    final sides = [
      for (final section in sidebar.sections.value)
        if (section.writable && !section.archived) section,
    ];
    return PanelCard(
      label: 'New calendar',
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading('New calendar', onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.lg),
            SettingsField(
              controller: _name,
              label: 'Name',
              autofocus: true,
              onSubmitted: (_) => _create(),
              onChanged: (_) {
                if (_failure != null) setState(() => _failure = null);
              },
            ),
            const SizedBox(height: Space.md),
            SettingsLabel(
              'Colour',
              child: SwatchRow(chosen: _colour, onChosen: (name) => setState(() => _colour = name)),
            ),
            if (sides.length > 1) ...[
              const SizedBox(height: Space.md),
              SettingsLabel(
                'Keep it in',
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: MenuButton(
                    sidebar.section(_side)?.name ?? _side,
                    name: 'Keep it in',
                    entries: [
                      for (final section in sides)
                        MenuEntry(
                          section.name,
                          () => setState(() => _side = section.id),
                          checked: section.id == _side,
                        ),
                    ],
                  ),
                ),
              ),
            ],
            if (_failure != null) FailureLine(_failure!),
            const SizedBox(height: Space.xl),
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                LabelButton('Cancel', onPressed: () => Navigator.of(context).pop()),
                const SizedBox(width: Space.sm),
                LabelButton(
                  'Make calendar',
                  tone: ButtonTone.primary,
                  busy: _busy,
                  onPressed: _create,
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
