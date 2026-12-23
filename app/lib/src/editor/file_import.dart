// Files put in a page (docs/01 §3): an image pasted from the clipboard, an image file's
// path pasted as text, or files dropped on the page. Each is stored through app-core's
// attachment import, its embed written after the block holding the caret in the same
// commit, and the page then shows what app-core wrote. Progress and failures show in
// words while it runs.
import 'dart:async';
import 'dart:collection';
import 'dart:io';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../core/backend.dart';
import 'editor_backend.dart';
import 'editor_controller.dart';
import 'image_files.dart';
import 'model/selection.dart';
import 'review.dart';

// The vault's limit on one attachment (vault-core MAX_ATTACHMENT_BYTES).
const maxAttachmentBytes = 100 * 1024 * 1024;

// The most lots of files that wait while others go in; more are turned away with a notice.
const maxWaitingBatches = 8;

final insertableImages = insertableImageTypes.keys.toList();

sealed class ImportStatus {
  const ImportStatus();
}

class ImportRunning extends ImportStatus {
  const ImportRunning(this.name);

  final String name;
}

class ImportFailed extends ImportStatus {
  const ImportFailed(this.words);

  final String words;
}

// A file to put in: its name (null for a pasted image) and a way to read it.
typedef IncomingFile = ({
  String? name,
  Future<int> Function() size,
  Future<Uint8List> Function() read,
});

Future<List<IncomingFile>> _pickFiles() async {
  final picked = await FilePicker.platform.pickFiles(
    dialogTitle: 'Choose files to add',
    allowMultiple: true,
  );
  return [
    for (final chosen in picked?.files ?? const <PlatformFile>[])
      if (chosen.path case final path?)
        (name: chosen.name, size: File(path).length, read: File(path).readAsBytes),
  ];
}

class FileImport {
  FileImport({
    required this.backend,
    required this.path,
    required this.editor,
    required this._write,
  });

  final EditorBackend backend;
  final String path;
  final EditorController editor;
  final PageWrite _write;
  final status = ValueNotifier<ImportStatus?>(null);
  // Asks for files in the system's dialog; tests give their own.
  Future<List<IncomingFile>> Function() pick = _pickFiles;
  final _waiting = Queue<List<IncomingFile>>();
  var _running = false;
  var _turnedAway = false;
  var _disposed = false;

  void dismiss() => status.value = null;

  // The slash menu's File: files chosen in the system's dialog go in after the caret's block.
  Future<void> choose() async {
    if (!editor.editable) return;
    final files = await pick();
    if (files.isNotEmpty) await put(files);
  }

  // A paste: the clipboard's image when it holds no text, or the image file `text` names.
  // True when it was a file, which then goes in.
  Future<bool> paste(String? text) async {
    if (!editor.editable) return false;
    final trimmed = text?.trim() ?? '';
    if (trimmed.isEmpty) {
      final png = await backend.clipboardImage();
      if (png == null) return false;
      unawaited(put([(name: null, size: () async => png.length, read: () async => png)]));
      return true;
    }
    if (trimmed.contains('\n') || !isImageFile(trimmed)) return false;
    final file = File(trimmed.startsWith('file://') ? Uri.parse(trimmed).toFilePath() : trimmed);
    if (!file.isAbsolute || !await file.exists()) return false;
    unawaited(put([(name: file.uri.pathSegments.last, size: file.length, read: file.readAsBytes)]));
    return true;
  }

  // An image a phone's keyboard inserted, as its clipboard paste or a GIF; it goes in after
  // the caret's block, named for its kind so the vault keeps its format.
  void inserted(KeyboardInsertedContent content) {
    final bytes = content.data;
    final extension = insertableImageTypes[content.mimeType];
    if (!editor.editable || bytes == null || extension == null) return;
    unawaited(
      put([
        (name: 'Pasted image.$extension', size: () async => bytes.length, read: () async => bytes),
      ]),
    );
  }

  // Files dropped at `global`: the caret goes there, then each goes in after its block.
  Future<void> dropped(List<IncomingFile> files, Offset global) async {
    if (!editor.editable || files.isEmpty) return;
    final at = editor.positionAt(global);
    if (at != null) editor.setSelection(DocSelection.collapsed(at), focus: false);
    await put(files);
  }

  // Puts `files` in one after another; the first that fails stops the rest of them. Files
  // put while others go in wait their turn, up to [maxWaitingBatches] lots.
  Future<void> put(List<IncomingFile> files) async {
    if (_running) {
      if (_waiting.length < maxWaitingBatches) {
        _waiting.add(files);
      } else {
        _turnedAway = true;
      }
      return;
    }
    _running = true;
    ImportFailed? failed;
    for (var batch = files; ; batch = _waiting.removeFirst()) {
      final outcome = await _putBatch(batch);
      failed ??= outcome;
      if (_disposed || _waiting.isEmpty) break;
    }
    _running = false;
    if (_disposed) return;
    status.value =
        failed ??
        (_turnedAway
            ? const ImportFailed(
                'Some files weren’t added because too many were waiting. Add them again.',
              )
            : null);
    _turnedAway = false;
  }

  // One lot's files in order; why the first that fails couldn't go in, or null.
  Future<ImportFailed?> _putBatch(List<IncomingFile> files) async {
    for (final file in files) {
      if (_disposed) return null;
      final label = file.name ?? 'the pasted image';
      status.value = ImportRunning(label);
      try {
        final tooLarge = ImportFailed('“$label” is larger than 100 MB, the most a file can be.');
        if (await file.size() > maxAttachmentBytes) return tooLarge;
        final bytes = await file.read();
        if (bytes.length > maxAttachmentBytes) return tooLarge;
        await _write((rev) async {
          final imported = await backend.importFile(
            path,
            rev,
            at: await _spot(),
            name: file.name,
            bytes: bytes,
          );
          return imported.page;
        });
      } on StateError catch (error) {
        return ImportFailed('Couldn’t add $label. ${error.message}');
      } on Object catch (error) {
        return ImportFailed('Couldn’t add $label. ${failureWords(error)}');
      }
    }
    return null;
  }

  // The body line after the block holding the caret, as the React editor's importSpot works
  // it out; null (the end) when the page's Markdown doesn't start with that block's.
  Future<int?> _spot() async {
    final through = editor.jsonThroughCaret();
    if (through == null) return null;
    final prefix = await backend.pageMarkdown(through);
    final whole = await backend.pageMarkdown(editor.toJsonString());
    return whole.startsWith(prefix) ? '\n'.allMatches(prefix).length : null;
  }

  void dispose() {
    _disposed = true;
    _waiting.clear();
    status.dispose();
  }
}
