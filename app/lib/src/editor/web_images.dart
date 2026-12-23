// Web images in a note, `![alt](https://…)`: md-codec keeps their source as text with the
// `plainLink` mark, and this reads where each one is. Mirrors the web view's
// src/editor/webImages.js; both pass its fixture webImages.json. `WebImages` holds the
// reader's choice to load them, for as long as the page is open.
import 'dart:async';
import 'dart:collection';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';

import 'editor_controller.dart';
import 'model/inline.dart';
import 'model/line.dart';
import 'model/table_ops.dart';
import 'web_image_source.dart';

typedef WebImage = ({String alt, String address});

final _escape = RegExp(
  r'\\([!-/:-@\[-`{-~])|&(?:#x([0-9a-f]{1,6})|#(\d{1,7})|(amp|lt|gt|quot|apos));',
  caseSensitive: false,
);
const _entities = {'amp': '&', 'lt': '<', 'gt': '>', 'quot': '"', 'apos': "'"};
final _angled = RegExp(r'<((?:\\.|[^<>\\\n])*)>');
// What may follow the address: a title, then the end.
final _titleAndEnd = RegExp(
  r'''(?:\s+(?:"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|\((?:\\.|[^()\\])*\)))?\s*\)''',
);
final _spaces = RegExp(r'\s*');
final _definition = RegExp(r'^ {0,3}\[((?:\\.|[^\[\]\\])+)\]:[ \t]*\n?[ \t]*', multiLine: true);
final _webScheme = RegExp(r'^https?://[^/?#\\]', caseSensitive: false);
final _control = RegExp(r'\p{Cc}', unicode: true);

// `source` as it reads: escapes and entities resolved.
String _plainText(String source) => source.replaceAllMapped(_escape, (match) {
  if (match[1] case final escaped?) return escaped;
  if (match[4] case final name?) return _entities[name.toLowerCase()]!;
  final code = match[2] == null ? int.parse(match[3]!) : int.parse(match[2]!, radix: 16);
  return code > 0 && code <= 0x10ffff ? String.fromCharCode(code) : '\ufffd';
});

String _oneLine(String text) => text.replaceAll(RegExp(r'\s+'), ' ').trim();

String _labelKey(String label) => _oneLine(label).toLowerCase();

// The index of the bracket closing the one at `open`, or -1.
int _closingBracket(String source, int open) {
  var depth = 0;
  for (var at = open; at < source.length; at++) {
    switch (source[at]) {
      case r'\':
        at++;
      case '[':
        depth++;
      case ']':
        if (--depth == 0) return at;
    }
  }
  return -1;
}

// The link address at `at` and where it ends, or null.
({String address, int end})? _addressAt(String source, int at) {
  if (at > source.length) return null;
  final angled = _angled.matchAsPrefix(source, at);
  if (angled != null) return (address: _plainText(angled[1]!), end: angled.end);
  var depth = 0;
  var end = at;
  for (; end < source.length; end++) {
    if (source.codeUnitAt(end) <= 0x20) break;
    final char = source[end];
    if (char == r'\') {
      end++;
    } else if (char == '(') {
      depth++;
    } else if (char == ')') {
      if (depth == 0) break;
      depth--;
    }
  }
  end = math.min(end, source.length);
  return end > at ? (address: _plainText(source.substring(at, end)), end: end) : null;
}

// The addresses `source` defines, `[label]: address`, added to `definitions`; the first wins.
void _readDefinitions(String source, Map<String, String> definitions) {
  for (final match in _definition.allMatches(source)) {
    final found = _addressAt(source, match.end);
    if (found != null) definitions.putIfAbsent(_labelKey(match[1]!), () => found.address);
  }
}

// The image whose `!` is at `at`, and where it ends, or null.
(WebImage, int)? _imageAt(String source, int at, Map<String, String> definitions) {
  final close = _closingBracket(source, at + 1);
  if (close < 0) return null;
  final label = source.substring(at + 2, close);
  final alt = _oneLine(_plainText(label));
  final next = close + 1 < source.length ? source[close + 1] : '';
  if (next == '(') {
    final found = _addressAt(source, _spaces.matchAsPrefix(source, close + 2)!.end);
    final end = found == null ? null : _titleAndEnd.matchAsPrefix(source, found.end);
    if (end != null) return ((alt: alt, address: found!.address), end.end);
  }
  final second = next == '[' ? _closingBracket(source, close + 1) : -1;
  final named = second < 0 ? '' : source.substring(close + 2, second);
  final address = definitions[_labelKey(named.isEmpty ? label : named)];
  if (address == null) return null;
  return ((alt: alt, address: address), math.max(second, close) + 1);
}

// The web images of `sources`, the note's `plainLink` texts in order: for each text, its
// images. Images whose address can't be loaded are left out.
List<List<WebImage>> webImagesIn(List<String> sources) {
  final definitions = <String, String>{};
  for (final source in sources) {
    _readDefinitions(source, definitions);
  }
  return [for (final source in sources) _imagesOf(source, definitions)];
}

List<WebImage> _imagesOf(String source, Map<String, String> definitions) {
  final images = <WebImage>[];
  for (var at = 0; at < source.length; at++) {
    if (source[at] == r'\') {
      at++;
    } else if (source.startsWith('![', at)) {
      final found = _imageAt(source, at, definitions);
      if (found == null) continue;
      final (image, end) = found;
      at = end - 1;
      if (webAddress(image.address) != null) images.add(image);
    }
  }
  return images;
}

// `address` as one that may be loaded, or null: http and https only, with no user name or
// password, which would be sent.
Uri? webAddress(String address) {
  if (!_webScheme.hasMatch(address) || _control.hasMatch(address)) return null;
  final uri = Uri.tryParse(address);
  return uri == null || uri.host.isEmpty || uri.userInfo.isNotEmpty ? null : uri;
}

// What a picture is called: its alt text, else the website it is on.
String pictureLabel(WebImage image) =>
    image.alt.isNotEmpty ? image.alt : 'Image from ${webAddress(image.address)!.host}';

// Where images stand in the page: a line, and in a table its cell counted by rows (-1 else).
typedef ImageSpot = ({int line, int cell});

sealed class PictureState {
  const PictureState();
}

class PictureLoading extends PictureState {
  const PictureLoading();
}

class PictureLoaded extends PictureState {
  const PictureLoaded(this.picture);

  final WebPicture picture;
}

class PictureFailed extends PictureState {
  const PictureFailed(this.problem);

  final WebImageProblem problem;
}

// Encoded pictures kept for rows scrolled away; the oldest go first past this.
const _keptBytes = 64 * 1024 * 1024;
// A table shows all its pictures at once, however many.
const _loadsAtOnce = 4;

// The open page's web images and the choice to load them, which goes with the page.
// - Nothing is asked of any website before `load`.
// - `load` covers the addresses the page has then: one typed or synced in later waits for
//   another press.
// - The document is only read, so the page is never edited or saved by this.
class WebImages extends ChangeNotifier {
  WebImages(this._editor, this._open) {
    _editor.revision.addListener(_read);
    _editor.layout.addListener(_read);
    _read();
  }

  final EditorController _editor;
  final WebImageSource Function() _open;
  WebImageSource? _source;
  Map<ImageSpot, List<WebImage>> _images = const {};
  Set<String> _allowed = const {};
  final _pictures = <String, _Watched>{};
  final _failed = <String>{};
  // Asked for and not started yet, the first asked first.
  final _queue = Queue<(String, _Watched)>();
  var _loading = 0;
  var _closed = false;

  Iterable<WebImage> get _all => _images.values.expand((images) => images);

  int get waiting => _all.where((image) => !_allowed.contains(image.address)).length;

  int get shown => _all.where((image) => _allowed.contains(image.address)).length;

  int get failed => _all.where((image) => _failed.contains(image.address)).length;

  // The images to show below the text at `spot`; none before `load`.
  List<WebImage> shownAt(ImageSpot spot) => _allowed.isEmpty
      ? const []
      : [
          for (final image in _images[spot] ?? const <WebImage>[])
            if (_allowed.contains(image.address)) image,
        ];

  void load() {
    _allowed = {for (final image in _all) image.address};
    notifyListeners();
  }

  // The picture at `address`, asked for the first time a row shows it.
  ValueListenable<PictureState> watch(String address) {
    final kept = _pictures.remove(address);
    if (kept != null) return _pictures[address] = kept;
    final state = _pictures[address] = _Watched();
    _ask(address, state);
    return state;
  }

  void retry(String address) {
    final state = _pictures[address];
    if (state == null || state.value is! PictureFailed) return;
    state.value = const PictureLoading();
    _ask(address, state);
  }

  void _ask(String address, _Watched state) {
    if (!_closed && _loading < _loadsAtOnce) {
      unawaited(_load(address, state));
    } else {
      _queue.add((address, state));
    }
  }

  // Starts the next picture still on screen. Those scrolled away are forgotten, to be asked
  // for again when their row comes back.
  void _loadNext() {
    while (!_closed && _loading < _loadsAtOnce && _queue.isNotEmpty) {
      final (address, state) = _queue.removeFirst();
      if (state.isShown) {
        unawaited(_load(address, state));
      } else {
        _pictures.remove(address);
      }
    }
  }

  Future<void> _load(String address, _Watched state) async {
    _loading++;
    PictureState next;
    try {
      next = PictureLoaded(await (_source ??= _open()).load(webAddress(address)!));
    } on WebImageProblem catch (problem) {
      next = PictureFailed(problem);
    } finally {
      _loading--;
      _loadNext();
    }
    if (_closed) return;
    state.value = next;
    final changed = next is PictureFailed ? _failed.add(address) : _failed.remove(address);
    _dropOldest();
    if (changed) notifyListeners();
  }

  void _dropOldest() {
    var bytes = 0;
    for (final address in [..._pictures.keys].reversed) {
      if (_pictures[address]!.value case PictureLoaded(:final picture)) {
        // The newest stays however large.
        if (bytes > 0 && bytes + picture.bytes.length > _keptBytes) _pictures.remove(address);
        bytes += picture.bytes.length;
      }
    }
  }

  void _read() {
    final spots = <ImageSpot>[];
    final sources = <String>[];
    for (final line in _editor.document.lines) {
      for (final (cell, source) in _sourcesOf(line)) {
        spots.add((line: line.id, cell: cell));
        sources.add(source);
      }
    }
    if (spots.isEmpty && _images.isEmpty) return;
    final found = webImagesIn(sources);
    final images = {
      for (final (at, spot) in spots.indexed)
        if (found[at].isNotEmpty) spot: found[at],
    };
    if (_same(images, _images)) return;
    _images = images;
    notifyListeners();
  }

  @override
  void dispose() {
    _closed = true;
    _editor.revision.removeListener(_read);
    _editor.layout.removeListener(_read);
    _source?.close();
    super.dispose();
  }
}

class _Watched extends ValueNotifier<PictureState> {
  _Watched() : super(const PictureLoading());

  // Whether a row shows it.
  bool get isShown => hasListeners;
}

bool _same(Map<ImageSpot, List<WebImage>> a, Map<ImageSpot, List<WebImage>> b) =>
    a.length == b.length && a.entries.every((entry) => listEquals(entry.value, b[entry.key]));

// Lines don't change, so each one is read once.
final _sources = Expando<List<(int, String)>>();

// The `plainLink` text of `line`, or of each cell of a table, by cell.
List<(int, String)> _sourcesOf(Line line) => _sources[line] ??= [
  if (line.isText && line.kind != LineKind.code)
    if (_sourceOf(line.inline) case final source when source.isNotEmpty) (-1, source),
  if (line.node case final node? when node['type'] == 'table')
    for (var row = 0, columns = columnCount(node); row < rowCount(node); row++)
      for (var column = 0; column < columns; column++)
        if (_sourceOf(Inline.fromJson(cellContent(node, row, column))) case final source
            when source.isNotEmpty)
          (row * columns + column, source),
];

String _sourceOf(Inline inline) {
  final source = StringBuffer();
  for (final run in inline.runs) {
    // Other text between two links keeps them apart.
    source.write(run.marks.any((mark) => mark.type == 'plainLink') ? run.text : '\n\n');
  }
  return source.toString().trim();
}
