// A page's sub-pages as Table rows and Kanban cards (docs/03 §4 item 3), ported from
// src/folders/folderRows.js: columns, cell kinds, sorting, filtering and grouping.
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../rust/api/views.dart';

// A sub-page with its frontmatter read.
@immutable
class FolderRow {
  const FolderRow({
    required this.path,
    required this.title,
    required this.rev,
    required this.properties,
    this.icon,
  });

  factory FolderRow.of(FolderPage page) {
    final decoded = jsonDecode(page.propertiesJson);
    return FolderRow(
      path: page.path,
      title: page.title,
      icon: page.icon,
      rev: page.rev,
      properties: decoded is Map<String, Object?> ? decoded : const {},
    );
  }

  final String path;
  final String title;
  final String? icon;
  final String rev;
  final Map<String, Object?> properties;

  FolderRow withProperty(String key, Object? value) => FolderRow(
    path: path,
    title: title,
    icon: icon,
    rev: rev,
    properties: {...properties, key: value}..removeWhere((_, value) => value == null),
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
List<String> tableColumns(List<FolderRow> rows) {
  final keys = <String>{
    for (final row in rows)
      for (final key in row.properties.keys)
        if (!_notColumns.contains(key)) key,
  };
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

enum CellKind { status, access, tags, date, time, check, list, text }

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

// How the rows are ordered: by title or a column, ascending (1) or descending (-1).
@immutable
class FolderSort {
  const FolderSort(this.key, [this.direction = 1]);

  final String key;
  final int direction;

  // A header pressed: ascending first, then descending.
  FolderSort pressed(String column) =>
      column == key ? FolderSort(key, -direction) : FolderSort(column);

  @override
  bool operator ==(Object other) =>
      other is FolderSort && other.key == key && other.direction == direction;

  @override
  int get hashCode => Object.hash(key, direction);
}

int _statusRank(String value) {
  final at = statuses.indexWhere((each) => each.$1 == value);
  return at < 0 ? statuses.length : at;
}

String _sortText(FolderRow row, String key) => switch (key) {
  'title' => row.title,
  'tags' => tagsOf(row.properties).join(', '),
  _ => cellText(row.properties[key]),
};

// Rows by `sort`: status in workflow order, numbers by value, empty cells last either way.
List<FolderRow> sortRows(List<FolderRow> rows, FolderSort sort) {
  final key = sort.key;
  int order(FolderRow a, FolderRow b) {
    final (x, y) = (_sortText(a, key), _sortText(b, key));
    final empty = (x.isEmpty ? 1 : 0) - (y.isEmpty ? 1 : 0);
    if (empty != 0 || x.isEmpty) return empty != 0 ? empty : compareText(a.title, b.title);
    final (vx, vy) = (a.properties[key], b.properties[key]);
    final int byValue;
    if (key == 'status') {
      final rank = _statusRank(x) - _statusRank(y);
      byValue = rank != 0 ? rank : compareText(x, y);
    } else if (vx is num && vy is num) {
      byValue = vx.compareTo(vy);
    } else {
      byValue = compareText(x, y);
    }
    final directed = sort.direction * byValue;
    return directed != 0 ? directed : compareText(a.title, b.title);
  }

  return [...rows]..sort(order);
}

// Rows whose title or any cell holds `query`, any case.
List<FolderRow> filterRows(List<FolderRow> rows, String query) {
  final needle = query.trim().toLowerCase();
  if (needle.isEmpty) return rows;
  return [
    for (final row in rows)
      if (row.title.toLowerCase().contains(needle) ||
          row.properties.values.any((value) => cellText(value).toLowerCase().contains(needle)))
        row,
  ];
}

// Keys that work as a select: status always, and any other key whose values are short plain
// text with few distinct values (never dates, times, lists or yes/no).
const _mostGroups = 12;

List<String> groupKeys(List<FolderRow> rows) {
  final values = <String, Set<String>>{};
  final refused = <String>{};
  for (final row in rows) {
    for (final MapEntry(:key, :value) in row.properties.entries) {
      if (_notColumns.contains(key) || refused.contains(key)) continue;
      final kind = cellKind(key, value);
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
