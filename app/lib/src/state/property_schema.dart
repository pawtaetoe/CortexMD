// A page's own properties for its sub-pages (docs/01 §1, Saved Views), as its folder view and
// each sub-page's property bar use them: read from the views file beside the page, and
// defined, renamed and deleted there through vault-core, which changes the sub-pages' keys in
// the same write. A refused change says why in `failure` and reads them again.
import 'dart:async';

import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../folder/property_types.dart';
import '../rust/api/saved_views.dart';

// What the property menus change a page's properties through.
abstract interface class PropertyChanges {
  ValueListenable<List<PropertyDefinition>> get definitions;

  // Why `name` can't name a property beside the ones named `others`, or null when it can.
  String? propertyNameProblem(String name, Iterable<String> others);

  // Adds a property, or changes the type or choices of the one by its name; false when
  // refused.
  Future<bool> defineProperty(PropertyDefinition property);

  // Renames a property, its values and the views naming it; false when refused.
  Future<bool> renameProperty(String from, String to);

  // Deletes a property with its values and the views' mentions of it; what was taken, for
  // `restoreProperty`, or null when refused.
  Future<DeletedFolderProperty?> deleteProperty(String name);

  Future<bool> restoreProperty(DeletedFolderProperty deleted);

  // Why the last change was refused, for the panel that asked: the page behind it no longer
  // says so.
  String? takeFailure();
}

class PropertySchema implements PropertyChanges {
  PropertySchema(this._backend, this.page);

  final Backend _backend;
  // The page whose sub-pages have these properties.
  final String page;
  @override
  final ValueNotifier<List<PropertyDefinition>> definitions = ValueNotifier(const []);
  // Why the last change was refused, in plain words.
  final failure = ValueNotifier<String?>(null);
  var _reading = 0;
  var _disposed = false;

  String get _file => '${page.replaceFirst(RegExp(r'\.md$'), '')}.views.yaml';

  void dispose() {
    _disposed = true;
    definitions.dispose();
    failure.dispose();
  }

  PropertyDefinition? of(String name) =>
      definitions.value.where((each) => each.name == name).firstOrNull;

  // Reads the definitions; a file that can't be read leaves the last ones, as the folder
  // view says why.
  Future<void> load() async {
    final reading = ++_reading;
    try {
      final set = await _backend.folderViews(page);
      if (reading == _reading) take(set.properties);
    } on Object {
      return;
    }
  }

  // Shows `read`, unless the page was left: an Undo then still writes through the backend.
  void take(List<PropertyDefinition> read) {
    if (!_disposed && !_same(read, definitions.value)) definitions.value = read;
  }

  // Pages changed elsewhere: read again when the views file is one of them.
  void changed(Iterable<String> paths) {
    if (paths.contains(_file)) unawaited(load());
  }

  @override
  String? propertyNameProblem(String name, Iterable<String> others) =>
      _backend.propertyNameProblem(name, others.toList());

  @override
  Future<bool> defineProperty(PropertyDefinition property) {
    final at = definitions.value.indexWhere((each) => each.name == property.name);
    return _changing('${at < 0 ? 'add' : 'change'} ${property.name}', () async {
      _show(at < 0 ? [...definitions.value, property] : ([...definitions.value]..[at] = property));
      await _backend.defineProperty(page, property);
    });
  }

  @override
  Future<bool> renameProperty(String from, String to) => _changing('rename $from', () async {
    _show([
      for (final each in definitions.value)
        each.name == from ? definition(to.trim(), each.type, each.choices) : each,
    ]);
    await _backend.renameProperty(page, from: from, to: to.trim());
  });

  @override
  Future<DeletedFolderProperty?> deleteProperty(String name) async {
    DeletedFolderProperty? deleted;
    await _changing('delete $name', () async {
      _show([
        for (final each in definitions.value)
          if (each.name != name) each,
      ]);
      deleted = await _backend.deleteProperty(page, name);
    });
    return deleted;
  }

  @override
  Future<bool> restoreProperty(DeletedFolderProperty deleted) =>
      _changing('put ${deleted.property.name} back', () => _backend.restoreProperty(page, deleted));

  @override
  String? takeFailure() {
    if (_disposed) return null;
    final why = failure.value;
    failure.value = null;
    return why;
  }

  void _show(List<PropertyDefinition> shown) {
    if (!_disposed) definitions.value = shown;
  }

  // Runs a change shown at once, then reads the definitions as written. A refusal is said
  // last, so a panel can take it before the page shows it.
  Future<bool> _changing(String what, Future<void> Function() change) async {
    failure.value = null;
    final before = definitions.value;
    String? refused;
    try {
      await change();
    } on Object catch (error) {
      refused = 'Couldn’t $what. ${failureWords(error)}';
      _show(before);
    }
    await load();
    if (!_disposed) failure.value = refused;
    return refused == null;
  }
}

bool _same(List<PropertyDefinition> a, List<PropertyDefinition> b) =>
    a.length == b.length &&
    [
      for (var at = 0; at < a.length; at++)
        a[at].name == b[at].name &&
            a[at].kind == b[at].kind &&
            listEquals(a[at].choices, b[at].choices),
    ].every((same) => same);
