// A page's sub-pages as Table rows, Kanban and Gallery cards and List lines (docs/03 §4 item
// 3), ported from src/folders/folderRows.js: columns, cell kinds and grouping. Filtering and
// sorting are vault-core's, through the bridge.
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../rust/api/saved_views.dart';

// A sub-page with its frontmatter read; `relations` the pages its `[[link]]` properties
// name, by key; `image` and `excerpt` its gallery card's, when asked for.
@immutable
class FolderRow {
  const FolderRow({
    required this.path,
    required this.title,
    required this.rev,
    required this.properties,
    this.icon,
    this.relations = const {},
    this.image,
    this.excerpt,
  });

  factory FolderRow.of(ViewRow row) {
    final decoded = jsonDecode(row.propertiesJson);
    return FolderRow(
      path: row.path,
      title: row.title,
      icon: row.icon,
      rev: row.rev,
      properties: decoded is Map<String, Object?> ? decoded : const {},
      relations: {for (final relation in row.relations) relation.property: relation.pages},
      image: row.image,
      excerpt: row.excerpt,
    );
  }

  final String path;
  final String title;
  final String? icon;
  final String rev;
  final Map<String, Object?> properties;
  final Map<String, List<RelatedPage>> relations;
  final String? image;
  final String? excerpt;

  // The row with `key` set to `value` (null removes it); `related` the pages a relation's
  // new value names, when it is one.
  FolderRow withProperty(String key, Object? value, {List<RelatedPage>? related}) => FolderRow(
    path: path,
    title: title,
    icon: icon,
    rev: rev,
    properties: {...properties, key: value}..removeWhere((_, value) => value == null),
    relations: {
      for (final MapEntry(key: each, :value) in relations.entries)
        if (each != key) each: value,
      key: ?related,
    },
    image: image,
    excerpt: excerpt,
  );
}

// The workflow's statuses in order, as the property bar names them.
const statuses = [
  ('active', 'Active'),
  ('review', 'Review'),
  ('backlog', 'Backlog'),
  ('done', 'Done'),
  ('archived', 'Archived'),
];

// Agent access, as the property bar names `write_policy`'s values.
const accessLevels = [
  ('human_locked', 'Read only'),
  ('review_only', 'Comment only'),
  ('append_only', 'Append to logs'),
  ('hybrid', 'Can edit'),
  ('agent_managed', 'Agent-managed'),
];

// Shown elsewhere (the title and icon in the first column) or never (cover, page id).
const _notColumns = {'title', 'icon', 'cover', 'id'};
// Keys the property bar knows lead, in its order; the rest follow by name.
const _leading = ['status', 'tags', 'type', 'write_policy', 'date', 'end', 'time', 'end_time'];
const _labels = {
  'status': 'Status',
  'tags': 'Tags',
  'type': 'Type',
  'author': 'Author',
  'write_policy': 'Agent access',
  'date': 'Date',
  'end': 'End date',
  'time': 'Time',
  'end_time': 'End time',
};

int compareText(String a, String b) {
  final order = a.toLowerCase().compareTo(b.toLowerCase());
  return order != 0 ? order : a.compareTo(b);
}

// The Table's columns after the title: each frontmatter key some row has.
List<String> tableColumns(List<FolderRow> rows) => orderColumns({
  for (final row in rows)
    for (final key in row.properties.keys)
      if (!_notColumns.contains(key)) key,
});

// Keys the property bar knows first, in its order, then the rest by name.
List<String> orderColumns(Set<String> keys) {
  int rank(String key) {
    final at = _leading.indexOf(key);
    return at < 0 ? _leading.length : at;
  }

  return keys.toList()..sort((a, b) {
    final byRank = rank(a) - rank(b);
    return byRank != 0 ? byRank : compareText(a, b);
  });
}

String columnLabel(String key) => _labels[key] ?? key;

String statusLabel(String status) {
  if (status.isEmpty) return 'No status';
  return statuses.where((each) => each.$1 == status).firstOrNull?.$2 ?? status;
}

String accessLabel(String value) =>
    accessLevels.where((each) => each.$1 == value).firstOrNull?.$2 ?? value;

enum CellKind { status, access, tags, date, time, check, relation, list, text }

// A row's cell kind: a relation when its value is made of `[[links]]`.
CellKind kindOf(FolderRow row, String key) =>
    row.relations.containsKey(key) ? CellKind.relation : cellKind(key, row.properties[key]);

CellKind cellKind(String key, Object? value) => switch (key) {
  'status' => CellKind.status,
  'write_policy' => CellKind.access,
  'tags' => CellKind.tags,
  'date' || 'end' => CellKind.date,
  'time' || 'end_time' => CellKind.time,
  _ when value is bool => CellKind.check,
  _ when value is List || value is Map => CellKind.list,
  _ => CellKind.text,
};

// A value as plain text: lists joined, maps as JSON, nothing as ''.
String cellText(Object? value) => switch (value) {
  null => '',
  List() => value.map(cellText).join(', '),
  Map() => jsonEncode(value),
  _ => '$value',
};

// The value to write for `text` typed over `previous`: none when blank, a number when the key
// held one and the text still reads as one, else the text.
Object? typedValue(String text, Object? previous) {
  final trimmed = text.trim();
  if (trimmed.isEmpty) return null;
  final number = num.tryParse(trimmed);
  return previous is num && number != null ? number : trimmed;
}

List<String> tagsOf(Map<String, Object?> properties) => switch (properties['tags']) {
  final List<Object?> tags => [
    for (final tag in tags)
      if (tag is String || tag is num || tag is bool) '$tag',
  ],
  final String tag when tag.isNotEmpty => [tag],
  _ => const [],
};

// Keys that work as a select: status always, and any other key whose values are short plain
// text with few distinct values (never dates, times, lists or yes/no).
const _mostGroups = 12;

List<String> groupKeys(List<FolderRow> rows) {
  final values = <String, Set<String>>{};
  final refused = <String>{};
  for (final row in rows) {
    for (final MapEntry(:key, :value) in row.properties.entries) {
      if (_notColumns.contains(key) || refused.contains(key)) continue;
      final kind = kindOf(row, key);
      if (kind != CellKind.text && kind != CellKind.status && kind != CellKind.access) {
        refused.add(key);
        continue;
      }
      (values[key] ??= {}).add(cellText(value));
    }
  }
  final keys = [
    for (final MapEntry(:key, value: found) in values.entries)
      if (!refused.contains(key) && found.length <= _mostGroups && key != 'status') key,
  ]..sort(compareText);
  return ['status', ...keys];
}

// A group of rows sharing a value of the grouping key; `value` '' holds those with none.
@immutable
class RowGroup {
  const RowGroup(this.value, this.label, this.rows);

  final String value;
  final String label;
  final List<FolderRow> rows;
}

// Rows grouped by `key`, each keeping their order: for status the five in workflow order,
// then other values by name, then "No status"; for other keys their values by name, then the
// rows with none. Status always lists its five, so a card can move to any.
List<RowGroup> groupRows(List<FolderRow> rows, String key) {
  final byValue = <String, List<FolderRow>>{};
  for (final row in rows) {
    (byValue[cellText(row.properties[key])] ??= []).add(row);
  }
  final known = key == 'status' ? [for (final status in statuses) status.$1] : <String>[];
  final others = byValue.keys.where((value) => value.isNotEmpty && !known.contains(value)).toList()
    ..sort(compareText);
  String label(String value) => key == 'status'
      ? statusLabel(value)
      : value.isEmpty
      ? 'No ${columnLabel(key).toLowerCase()}'
      : key == 'write_policy'
      ? accessLabel(value)
      : value;
  return [
    for (final value in [...known, ...others, ''])
      RowGroup(value, label(value), byValue[value] ?? const []),
  ];
}
