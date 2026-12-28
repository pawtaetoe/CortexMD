// Names the app has left behind stay out of what it says: a vault is a notes folder, an admin
// key is an admin token, "for good" is forever, and the pages inside a page are its sub-pages.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

final _old = RegExp(r'\bvaults?\b|\badmin key|\bfor good\b|\bpages inside\b', caseSensitive: false);
// A name put into the words, such as $vault or ${vault.name}.
final _simpleName = RegExp(r'\$\{[\w.!?()\[\]]*\}|\$\w+');
final _string = RegExp(
  r"'(?:[^'\\]|\\.)*'"
  '|'
  r'"(?:[^"\\]|\\.)*"',
);

// The old names in the strings of `line` that read as words: keys, ids and paths have no space,
// and a log line isn't shown. A string inside another's interpolation goes unseen.
List<String> _oldNames(String line) {
  if (line.trimLeft().startsWith(RegExp(r'//|debugPrint\('))) return const [];
  return [
    for (final string in _string.allMatches(line.replaceAll(_simpleName, '_')))
      if (string[0]!.contains(' '))
        for (final name in _old.allMatches(string[0]!)) name[0]!,
  ];
}

void main() {
  test('no words of the app use an old name', () {
    final found = <String>[];
    for (final file in Directory('lib/src').listSync(recursive: true).whereType<File>()) {
      final path = file.path.replaceAll(r'\', '/');
      if (!path.endsWith('.dart') || path.startsWith('lib/src/rust/')) continue;
      for (final (at, line) in file.readAsLinesSync().indexed) {
        for (final name in _oldNames(line)) {
          found.add('$path:${at + 1} says "$name"');
        }
      }
    }
    expect(found, isEmpty);
  });

  group('the search', () {
    test('finds an old name in a sentence', () {
      expect(_oldNames("const words = 'This vault is open.';"), ['vault']);
      expect(_oldNames("title: 'Deleted \${item.title} for good.',"), ['for good']);
    });

    test('passes keys, comments, log lines and names put into the words', () {
      expect(_oldNames("debugPrint('No vault is open');"), isEmpty);
      expect(_oldNames("keywords: const ['vault', 'open-vault'],"), isEmpty);
      expect(_oldNames("// Opens 'the vault' again."), isEmpty);
      expect(_oldNames("label: 'Open \${vault.name}, or \$vault',"), isEmpty);
    });
  });
}
