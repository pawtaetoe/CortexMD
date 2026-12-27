// A page's own property for its sub-pages, made or changed in a panel (its name, its type, and
// a select's choices), and its menu in the property bar and the Table's header.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../folder/property_types.dart';
import '../../rust/api/saved_views.dart';
import '../../state/notices.dart';
import '../../state/property_schema.dart';
import '../kit/app_select.dart';
import '../kit/buttons.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import '../settings/settings_parts.dart';

IconData propertyTypeIcon(PropertyType type) => switch (type) {
  PropertyType.text => Icons.notes,
  PropertyType.number => Icons.tag,
  PropertyType.select => Icons.arrow_drop_down_circle_outlined,
  PropertyType.multiSelect => Icons.checklist,
  PropertyType.date => Icons.calendar_today_outlined,
  PropertyType.checkbox => Icons.check_box_outlined,
  PropertyType.url => Icons.link,
};

// The panel for a new property of `owner`'s sub-pages, which are inside `folder`; its
// definition once written, null when closed.
Future<PropertyDefinition?> addProperty(
  BuildContext context, {
  required PropertyChanges owner,
  required String folder,
}) => showPanel<PropertyDefinition>(
  context,
  (context) => _PropertyEditor(folder: folder, owner: owner),
);

// The panel for changing `property`.
Future<void> editProperty(
  BuildContext context, {
  required PropertyChanges owner,
  required PropertyDefinition property,
  required String folder,
}) => showPanel<PropertyDefinition>(
  context,
  (context) => _PropertyEditor(folder: folder, owner: owner, editing: property),
);

// A property's menu, after `before`: Edit property… changes its name, type or choices on
// every page inside `folder`; Delete property takes it from them all, said with Undo.
// `fromStart` hangs it from the anchor's left edge.
Future<void> showPropertyMenu(
  BuildContext anchor, {
  required PropertyChanges owner,
  required PropertyDefinition property,
  required String folder,
  Notices? notices,
  List<MenuItem?> before = const [],
  bool fromStart = false,
}) => showMenuFrom(anchor, fromStart: fromStart, [
  ...before,
  if (before.isNotEmpty) null,
  MenuEntry('Edit property…', icon: Icons.edit_outlined, () {
    if (anchor.mounted) editProperty(anchor, owner: owner, property: property, folder: folder);
  }),
  MenuEntry(
    'Delete property',
    icon: Icons.delete_outline,
    destructive: true,
    hint: 'From every sub-page of $folder',
    () async {
      final deleted = await owner.deleteProperty(property.name);
      if (deleted == null) return;
      notices?.say(
        'Deleted ${property.name} from every sub-page of $folder.',
        actionLabel: 'Undo',
        action: () async {
          await owner.restoreProperty(deleted);
        },
      );
    },
  ),
]);

// Writes the property itself and closes once it is kept, so a refusal loses nothing typed.
class _PropertyEditor extends StatefulWidget {
  const _PropertyEditor({required this.folder, required this.owner, this.editing});

  final String folder;
  final PropertyChanges owner;
  // Null for a new property.
  final PropertyDefinition? editing;

  @override
  State<_PropertyEditor> createState() => _PropertyEditorState();
}

class _PropertyEditorState extends State<_PropertyEditor> with RunsBusy<_PropertyEditor> {
  // The property as last written: a new name stays even when the rest is then refused.
  late var _written = widget.editing;
  late final _name = TextEditingController(text: widget.editing?.name ?? '');
  late var _type = widget.editing?.type ?? PropertyType.text;
  late final _choices = [
    for (final choice in widget.editing?.choices ?? const <String>[])
      TextEditingController(text: choice),
  ];
  // Why the name can't be used, under it; `failure` is why the save was refused.
  String? _problem;

  @override
  void dispose() {
    _name.dispose();
    for (final choice in _choices) {
      choice.dispose();
    }
    super.dispose();
  }

  void _addChoice() => setState(() => _choices.add(TextEditingController()));

  void _removeChoice(int at) => setState(() => _choices.removeAt(at).dispose());

  Future<void> _keep() async {
    if (busy) return;
    final name = _name.text.trim();
    final others = [
      for (final each in widget.owner.definitions.value)
        if (each.name != _written?.name) each.name,
    ];
    final problem = widget.owner.propertyNameProblem(name, others);
    if (problem != null) {
      setState(() => _problem = problem);
      return;
    }
    final typed = definition(
      name,
      _type,
      cleanChoices([for (final choice in _choices) choice.text]),
    );
    await runBusy(() async {
      final kept = await _write(typed);
      // Closed meanwhile: the page says why it was refused.
      if (!mounted || !panelOpen(context)) return;
      if (kept) return Navigator.of(context).pop(typed);
      failure = widget.owner.takeFailure();
    });
  }

  // A new name renames it everywhere first, then a new type or new choices are written.
  Future<bool> _write(PropertyDefinition typed) async {
    final owner = widget.owner;
    var written = _written;
    if (written != null && written.name != typed.name) {
      if (!await owner.renameProperty(written.name, typed.name)) return false;
      written = PropertyDefinition(name: typed.name, kind: written.kind, choices: written.choices);
      _written = written;
    }
    final same =
        written != null && written.kind == typed.kind && listEquals(written.choices, typed.choices);
    return same || await owner.defineProperty(typed);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final written = _written;
    final adding = written == null;
    final title = adding ? 'New property' : 'Edit ${written.name}';
    return PanelCard(
      label: title,
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelIntro(
              title,
              words: adding
                  ? 'Every page inside ${widget.folder} can have it.'
                  : 'Renaming it renames it on every page inside ${widget.folder}. '
                        'A new type, or a renamed choice, keeps each page’s value as it is.',
              onClose: () => Navigator.of(context).pop(),
            ),
            const SizedBox(height: Space.lg),
            SettingsField(
              controller: _name,
              label: 'Name',
              autofocus: true,
              onChanged: (_) {
                if (_problem != null) setState(() => _problem = null);
              },
              onSubmitted: (_) => _keep(),
            ),
            if (_problem != null) FailureLine(_problem!),
            const SizedBox(height: Space.md),
            AppSelect<PropertyType>(
              label: 'Type',
              value: _type,
              options: [
                for (final type in PropertyType.values)
                  AppSelectOption(type, type.label, icon: propertyTypeIcon(type)),
              ],
              onChanged: (type) => setState(() => _type = type),
            ),
            if (_type.hasChoices) ...[
              const SizedBox(height: Space.md),
              Text(
                'Choices',
                style: TextStyle(fontSize: Font.small, color: palette.muted),
              ),
              const SizedBox(height: Space.xs),
              for (final (at, choice) in _choices.indexed)
                Padding(
                  padding: const EdgeInsets.only(bottom: Space.xs),
                  child: Row(
                    children: [
                      Expanded(
                        child: SettingsField(
                          key: ObjectKey(choice),
                          controller: choice,
                          label: 'Choice ${at + 1}',
                          autofocus: choice.text.isEmpty,
                          onSubmitted: (_) => _addChoice(),
                        ),
                      ),
                      Pressable(
                        onPressed: () => _removeChoice(at),
                        label: 'Remove choice ${at + 1}',
                        padding: const EdgeInsets.all(Space.sm),
                        child: Icon(Icons.close, size: 15, color: palette.muted),
                      ),
                    ],
                  ),
                ),
              Align(
                alignment: Alignment.centerLeft,
                child: LabelButton('Add a choice', onPressed: _addChoice),
              ),
            ],
            if (failure case final failure?) FailureLine(failure),
            const SizedBox(height: Space.xl),
            PanelFooter(action: adding ? 'Add property' : 'Save', busy: busy, onAction: _keep),
          ],
        ),
      ),
    );
  }
}
