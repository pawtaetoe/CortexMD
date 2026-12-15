// What the window keeps on this device and never in a note (docs/03 §4): the theme, which
// sections are folded, the tabs and the recent pages. One small JSON file in the app's data
// folder; tests keep it in memory.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

abstract interface class DeviceStore {
  Object? read(String key);

  // Kept from now on; `null` drops the key.
  void write(String key, Object? value);

  // Writes what waits now, as before the app restarts.
  Future<void> flush();
}

class MemoryDeviceStore implements DeviceStore {
  final _values = <String, Object?>{};

  @override
  Object? read(String key) => _values[key];

  @override
  void write(String key, Object? value) =>
      value == null ? _values.remove(key) : _values[key] = value;

  @override
  Future<void> flush() async {}
}

// Writes wait a moment, so a burst of changes (tabs while dragging) writes once.
const _quiet = Duration(milliseconds: 300);

class FileDeviceStore implements DeviceStore {
  FileDeviceStore(this._file) : _values = _load(_file);

  final File _file;
  final Map<String, Object?> _values;
  Timer? _soon;

  static Map<String, Object?> _load(File file) {
    try {
      final decoded = jsonDecode(file.readAsStringSync());
      return decoded is Map<String, Object?> ? decoded : {};
    } on PathNotFoundException {
      return {};
    } on Object catch (error) {
      // A damaged file starts afresh; it only held view state.
      stderr.writeln('Couldn’t read ${file.path}, so the window starts afresh: $error');
      return {};
    }
  }

  @override
  Object? read(String key) => _values[key];

  @override
  void write(String key, Object? value) {
    value == null ? _values.remove(key) : _values[key] = value;
    _soon?.cancel();
    _soon = Timer(_quiet, _save);
  }

  @override
  Future<void> flush() async {
    final waiting = _soon?.isActive ?? false;
    _soon?.cancel();
    if (waiting) await _save();
  }

  // Replaced whole, so a crash never leaves half a file.
  Future<void> _save() async {
    final next = File('${_file.path}.next');
    try {
      await _file.parent.create(recursive: true);
      await next.writeAsString(jsonEncode(_values), flush: true);
      await next.rename(_file.path);
    } on Object catch (error) {
      stderr.writeln('Couldn’t keep the window’s state in ${_file.path}: $error');
    }
  }
}
