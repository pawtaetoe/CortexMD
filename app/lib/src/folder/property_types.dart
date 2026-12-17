// A page's own properties for its sub-pages (docs/01 §1, Saved Views): the types one can
// have, the names it can't take, and a typed value as frontmatter holds it. The definitions
// live in the views file beside the page; the values are plain frontmatter keys.
import '../rust/api/saved_views.dart';

enum PropertyType {
  text('text', 'Text'),
  number('number', 'Number'),
  select('select', 'Select'),
  multiSelect('multi-select', 'Multi-select'),
  date('date', 'Date'),
  checkbox('checkbox', 'Checkbox'),
  url('url', 'URL');

  const PropertyType(this.stored, this.label);

  // As the views file spells it.
  final String stored;
  final String label;

  bool get hasChoices => this == select || this == multiSelect;

  static PropertyType of(String stored) =>
      values.where((type) => type.stored == stored).firstOrNull ?? text;
}

extension DefinitionType on PropertyDefinition {
  PropertyType get type => PropertyType.of(kind);
}

PropertyDefinition definition(String name, PropertyType type, [List<String> choices = const []]) =>
    PropertyDefinition(
      name: name,
      kind: type.stored,
      choices: type.hasChoices ? choices : const [],
    );

// Keys the app already gives a meaning, as vault-core lists them.
const _builtIn = {
  'title',
  'type',
  'status',
  'author',
  'write_policy',
  'review_mode',
  'tags',
  'icon',
  'cover',
  'id',
  'date',
  'end',
  'time',
  'end_time',
  'color',
  'calendar',
};

bool _same(String a, String b) => a.trim().toLowerCase() == b.trim().toLowerCase();

// Why `name` can't name a property beside `others`, or null when it can; vault-core says the
// same.
String? propertyNameProblem(String name, Iterable<PropertyDefinition> others) {
  final trimmed = name.trim();
  if (trimmed.isEmpty) return 'Give the property a name.';
  if (_builtIn.any((known) => _same(known, trimmed))) {
    return 'CortexMD already has a property by that name. Pick another name.';
  }
  if (others.any((other) => _same(other.name, trimmed))) {
    return 'Another property already has that name.';
  }
  return null;
}

// `choices` trimmed, blanks and repeats (any case) left out, in order.
List<String> cleanChoices(Iterable<String> choices) {
  final kept = <String>[];
  for (final choice in choices) {
    final trimmed = choice.trim();
    if (trimmed.isNotEmpty && !kept.any((each) => _same(each, trimmed))) kept.add(trimmed);
  }
  return kept;
}

// A multi-select's values: a list's items, or one value alone.
List<String> pickedOf(Object? value) => switch (value) {
  null => const [],
  final List<Object?> items => [
    for (final item in items)
      if (item != null && '$item'.trim().isNotEmpty) '$item',
  ],
  _ when '$value'.trim().isEmpty => const [],
  _ => ['$value'],
};

// `picked` with `choice` added or taken out; null once none are left.
List<String>? toggled(List<String> picked, String choice) {
  final next = picked.contains(choice)
      ? [
          for (final each in picked)
            if (each != choice) each,
        ]
      : [...picked, choice];
  return next.isEmpty ? null : next;
}

// The number `text` reads as; null when it reads as none.
num? numberOf(String text) {
  final number = num.tryParse(text.trim());
  return number != null && number.isFinite ? number : null;
}
