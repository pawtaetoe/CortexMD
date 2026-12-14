// One branch's file tree in the Code tab (Phase D): the visible rows as a flat list, folders
// opened and closed in place. The whole tree comes in one read; when GitHub cut it short, a
// folder is read when it is first opened. Only the rows list changes when a folder does.
import 'package:flutter/foundation.dart';

import '../core/backend.dart';
import '../core/github_calls.dart';
import '../rust/api/github_code.dart';

@immutable
class CodeTreeRow {
  const CodeTreeRow(this.entry, this.depth, {this.open = false, this.reading = false});

  final TreeEntry entry;
  final int depth;
  // A folder shown open, or being read.
  final bool open;
  final bool reading;

  bool get isFolder => entry.kind == 'dir';

  String get name => entry.path.substring(entry.path.lastIndexOf('/') + 1);
}

class CodeTreeState {
  CodeTreeState(this._github, this.repo, this.branch);

  final GitHubCalls _github;
  final String repo;
  final String branch;

  final rows = ValueNotifier<List<CodeTreeRow>>(const []);
  // Whether the tree has come in.
  final ready = ValueNotifier(false);
  // What the tree or a folder failed with, in words.
  final failure = ValueNotifier<String?>(null);
  // The file open beside the tree.
  final selected = ValueNotifier<String?>(null);

  var _truncated = false;
  // Each folder's entries, folders first; the root is ''.
  final _children = <String, List<TreeEntry>>{};
  // The folders whose entries are known: all of them, unless the tree was cut short.
  final _known = <String>{''};
  final _open = <String>{};
  final _reading = <String>{};

  bool get truncated => _truncated;

  Future<void> load() async {
    failure.value = null;
    try {
      final tree = await _github.tree(repo, branch);
      _truncated = tree.truncated;
      _add(tree.entries);
      if (!_truncated) {
        _known.addAll([
          for (final entry in tree.entries)
            if (entry.kind == 'dir') entry.path,
        ]);
      }
      ready.value = true;
      _flatten();
    } on Object catch (error) {
      failure.value = failureWords(error);
    }
  }

  static String _parent(String path) {
    final at = path.lastIndexOf('/');
    return at < 0 ? '' : path.substring(0, at);
  }

  void _add(List<TreeEntry> entries) {
    final grouped = <String, List<TreeEntry>>{};
    for (final entry in entries) {
      (grouped[_parent(entry.path)] ??= []).add(entry);
    }
    for (final MapEntry(key: parent, value: listed) in grouped.entries) {
      listed.sort((a, b) {
        final folders = (b.kind == 'dir' ? 1 : 0) - (a.kind == 'dir' ? 1 : 0);
        if (folders != 0) return folders;
        return a.path.toLowerCase().compareTo(b.path.toLowerCase());
      });
      _children[parent] = listed;
    }
  }

  void _flatten() {
    final out = <CodeTreeRow>[];
    void walk(String parent, int depth) {
      for (final entry in _children[parent] ?? const <TreeEntry>[]) {
        final open = entry.kind == 'dir' && _open.contains(entry.path);
        out.add(CodeTreeRow(entry, depth, open: open, reading: _reading.contains(entry.path)));
        if (open) walk(entry.path, depth + 1);
      }
    }

    walk('', 0);
    rows.value = out;
  }

  // Opens a closed folder or closes an open one. A cut-short tree reads the folder first.
  Future<void> toggle(String path) async {
    if (!_open.add(path)) {
      _open.remove(path);
      _flatten();
      return;
    }
    if (_known.contains(path)) {
      _flatten();
      return;
    }
    _reading.add(path);
    _flatten();
    try {
      final folder = await _github.tree(repo, branch, path: path);
      _add(folder.entries);
      _known.add(path);
      failure.value = null;
    } on Object catch (error) {
      _open.remove(path);
      failure.value = failureWords(error);
    } finally {
      _reading.remove(path);
      _flatten();
    }
  }
}
