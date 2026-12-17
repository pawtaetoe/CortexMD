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

// The panel for a new property (`editing` null) or for changing one; `others` are the page's
// other properties, whose names it can't take. `folder` names the page they belong to.
Future<PropertyDefinition?> showPropertyEditor(
  BuildContext context, {
  required String folder,
  required List<PropertyDefinition> others,
  PropertyDefinition? editing,
}) => showPanel<PropertyDefinition>(
  context,
  (context) => _PropertyEditor(folder: folder, others: others, editing: editing),
);

// A new property for `owner`'s sub-pages from the panel; its definition once written, null
// when closed or refused.
Future<PropertyDefinition?> addProperty(
  BuildContext context, {
  required PropertyChanges owner,
  required String folder,
}) async {
  final added = await showPropertyEditor(context, folder: folder, others: owner.definitions.value);
  if (added == null) return null;
  return await owner.defineProperty(added) ? added : null;
}

// The panel for `property`: a new name renames it everywhere first, then a new type or new
// choices are written.
Future<void> editProperty(
  BuildContext context, {
  required PropertyChanges owner,
  required PropertyDefinition property,
  required String folder,
}) async {
  final edited = await showPropertyEditor(
    context,
    folder: folder,
    others: [
      for (final each in owner.definitions.value)
        if (each.name != property.name) each,
    ],
    editing: property,
  );
  if (edited == null) return;
  if (edited.name != property.name && !await owner.renameProperty(property.name, edited.name)) {
    return;
  }
  final changed = edited.kind != property.kind || !listEquals(edited.choices, property.choices);
  if (changed) await owner.defineProperty(edited);
}

// A property's menu, after `before`: Edit property… changes its name, type or choices on
// every page inside `folder`; Delete property takes it from them all, said with Undo.
Future<void> showPropertyMenu(
  BuildContext anchor, {
  required PropertyChanges owner,
  required PropertyDefinition property,
  required String folder,
  Notices? notices,
  List<MenuItem?> before = const [],
}) => showMenuFrom(anchor, [
  ...before,
  if (before.isNotEmpty) null,
  MenuEntry('Edit property…', icon: Icons.edit_outlined, () {
    if (anchor.mounted) editProperty(anchor, owner: owner, property: property, folder: folder);
  }),
  MenuEntry('Delete property', icon: Icons.delete_outline, destructive: true, () async {
    final deleted = await owner.deleteProperty(property.name);
    if (deleted == null) return;
    notices?.say(
      'Deleted ${property.name} from the pages inside $folder.',
      actionLabel: 'Undo',
      action: () async {
        await owner.restoreProperty(deleted);
      },
    );
  }),
]);

class _PropertyEditor extends StatefulWidget {
  const _PropertyEditor({required this.folder, required this.others, this.editing});

  final String folder;
  final List<PropertyDefinition> others;
  final PropertyDefinition? editing;

  @override
  State<_PropertyEditor> createState() => _PropertyEditorState();
}

class _PropertyEditorState extends State<_PropertyEditor> {
  late final _name = TextEditingController(text: widget.editing?.name ?? '');
  late var _type = widget.editing?.type ?? PropertyType.text;
  late final _choices = [
    for (final choice in widget.editing?.choices ?? const <String>[])
      TextEditingController(text: choice),
  ];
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

  void _keep() {
    final name = _name.text.trim();
    final problem = propertyNameProblem(name, widget.others);
    if (problem != null) {
      setState(() => _problem = problem);
      return;
    }
    Navigator.of(context)
        .pop(definition(name, _type, cleanChoices([for (final choice in _choices) choice.text])));
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final adding = widget.editing == null;
    final title = adding ? 'New property' : 'Edit ${widget.editing!.name}';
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
                        'A new type keeps each page’s value as it is.',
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
            const SizedBox(height: Space.xl),
            PanelFooter(action: adding ? 'Add property' : 'Save', onAction: _keep),
          ],
        ),
      ),
    );
  }
}
