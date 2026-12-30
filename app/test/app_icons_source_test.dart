// Only the icon map, lib/src/ui/kit/app_icons.dart, names an icon set: everything else asks
// for an icon by what it means, so the set can change in one place.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const _map = 'lib/src/ui/kit/app_icons.dart';

// AppIcons and CupertinoIcons end in the same letters, and are not this class.
final _use = RegExp(r'(?<!\w)Icons\.\w+');

// The set's own name, in code or comments; "tableRow" does not count.
final _set = RegExp(r'[Tt]abler(?![a-z])');

// Each match of [pattern] in lib, outside the map.
List<String> _found(RegExp pattern, {bool comments = false}) {
  final found = <String>[];
  for (final file in Directory('lib').listSync(recursive: true).whereType<File>()) {
    final path = file.path.replaceAll(r'\', '/');
    if (!path.endsWith('.dart') || path == _map) continue;
    final lines = file.readAsLinesSync();
    for (var i = 0; i < lines.length; i++) {
      if (!comments && lines[i].trimLeft().startsWith('//')) continue;
      for (final match in pattern.allMatches(lines[i])) {
        found.add('$path:${i + 1} names ${match.group(0)}');
      }
    }
  }
  return found;
}

void main() {
  test('no icon is named outside the map', () {
    final found = _found(_use);
    expect(found, isEmpty, reason: 'Use AppIcons: ${found.join(', ')}');
  });

  test('the icon set is named nowhere but the map', () {
    final found = _found(_set, comments: true);
    expect(found, isEmpty, reason: 'Only $_map names it: ${found.join(', ')}');
  });

  group('the pattern', () {
    test('finds an icon, alone or prefixed', () {
      expect(_use.hasMatch('Icon(Icons.add)'), isTrue);
      expect(_use.hasMatch('icon: material.Icons.add,'), isTrue);
    });

    test('passes the map’s own names and other classes', () {
      expect(_use.hasMatch('Icon(AppIcons.add)'), isFalse);
      expect(_use.hasMatch('CupertinoIcons.add'), isFalse);
    });

    test('finds the set’s name, not a table row', () {
      expect(_set.hasMatch('TablerIcons.plus'), isTrue);
      expect(_set.hasMatch('package:flutter_tabler_icons'), isTrue);
      expect(_set.hasMatch('tableRow, TableRow, tablerow'), isFalse);
    });
  });
}
