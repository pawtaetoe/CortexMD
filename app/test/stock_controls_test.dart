// The app builds no stock Material control outside lib/src/ui/kit/: switches, checkboxes,
// icon buttons, list tiles, progress indicators, menus, dropdowns and pickers all come from
// the kit, so they look and move alike.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const _banned = [
  'Switch',
  'SwitchListTile',
  'Checkbox',
  'CheckboxListTile',
  'IconButton',
  'ListTile',
  'CircularProgressIndicator',
  'LinearProgressIndicator',
  'MenuAnchor',
  'DropdownButton',
  'DropdownMenu',
  'PopupMenuButton',
  'showDatePicker',
  'showTimePicker',
];

// Pending U3a (AppSelect, AppDatePicker and AppTimePicker): these three still build
// stock controls. Delete each entry as its file moves to the kit.
const _pendingU3a = {
  'lib/src/ui/page/property_bar.dart': {'MenuAnchor'},
  'lib/src/ui/page/property_fields.dart': {'showDatePicker', 'showTimePicker'},
};

// A call or constructor: the name, then any type arguments or named constructor, then "(".
// A longer name that ends in one of these, like LockedSwitch, is a different widget.
final _use = RegExp(r'(?<![\w.])(' + _banned.join('|') + r')\s*(<[^>(]*>)?(\.\w+)?\s*\(');

void main() {
  test('no stock control is built outside the kit', () {
    final found = <String>[];
    for (final file in Directory('lib').listSync(recursive: true).whereType<File>()) {
      final path = file.path.replaceAll(r'\', '/');
      if (!path.endsWith('.dart') || path.startsWith('lib/src/ui/kit/')) continue;
      final pending = _pendingU3a[path] ?? const <String>{};
      final lines = file.readAsLinesSync();
      for (var i = 0; i < lines.length; i++) {
        if (lines[i].trimLeft().startsWith('//')) continue;
        for (final match in _use.allMatches(lines[i])) {
          final name = match.group(1)!;
          if (!pending.contains(name)) found.add('$path:${i + 1} builds $name');
        }
      }
    }

    expect(found, isEmpty, reason: 'Use the kit: ${found.join(', ')}');
  });

  group('the pattern', () {
    List<String> names(String code) => [for (final m in _use.allMatches(code)) m.group(1)!];

    test('finds a constructor, one with type arguments and a named one', () {
      expect(names('child: Switch(value: on)'), ['Switch']);
      expect(names('DropdownButton<String>(items: x)'), ['DropdownButton']);
      expect(names('IconButton.filled(onPressed: f)'), ['IconButton']);
      expect(names('await showDatePicker(context: c)'), ['showDatePicker']);
    });

    test('passes the kit’s own widgets, and a mention that builds nothing', () {
      expect(names('AppSwitch(value: on)'), isEmpty);
      expect(names('LockedSwitch(value: on)'), isEmpty);
      expect(names('child is Switch || child is Checkbox'), isEmpty);
      expect(names("'Switch to Week'"), isEmpty);
    });
  });
}
