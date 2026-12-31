// Pages' paths as app-core names them (`a/b.md`, `server:a.md`, `space:team:a.md`,
// `shared:plan:a.md`): their side, parent and where a move may take them (docs/01 §1,
// docs/03 §4, Moving Across). Paths compare case-insensitively, as the vault does.
import '../rust/api/app.dart';
import '../rust/api/sharing.dart';

const _sidePrefixes = ['space:', 'shared:'];

// The side `path` (or a row key) is on, as app-core's commands name it.
String sideOf(String path) {
  if (path.startsWith('server:')) return 'server';
  for (final prefix in _sidePrefixes) {
    if (!path.startsWith(prefix)) continue;
    final end = path.indexOf(':', prefix.length);
    if (end > prefix.length) return path.substring(0, end);
  }
  return 'local';
}

// The path inside its own side's vault, as links and files name it (`server:a.md` gives
// `a.md`).
String plainPath(String path) {
  final side = sideOf(path);
  return side == 'local' ? path : path.substring(side.length + 1);
}

// A page's file name without its folder or `.md` (`server:a/b.md` gives `b`).
String fileNameOf(String path) =>
    plainPath(path).split('/').last.replaceFirst(RegExp(r'\.md$'), '');

// Whether `path` is a template: a page under its side's root `templates/` folder, in any case.
bool isTemplate(String path) => plainPath(path).toLowerCase().startsWith('templates/');

// Whether `path` is a page shared with the user, which can't be moved, renamed or binned.
bool isSharedRoot(String path) => sideOf(path).startsWith('shared:') && parentOf(path) == null;

// Whether `path` can be shared: only pages on the server can.
bool canShare(String path) => sideOf(path) == 'server';

// Whether others reach `path`: in a space, shared with the user, or under one of the pages the
// user shares (`marks`).
bool othersReach(String path, Iterable<SharedMark> marks) =>
    _standsApart(sideOf(path)) || marks.any((mark) => isWithin(path, mark.path));

bool _standsApart(String side) => side.startsWith('space:') || side.startsWith('shared:');

String _slug(String path) => path.replaceFirst(RegExp(r'\.md$'), '').toLowerCase();

// Whether `path` is `page` or one of its sub-pages, at any depth.
bool isWithin(String path, String page) {
  final inner = _slug(path);
  final outer = _slug(page);
  return inner == outer || inner.startsWith('$outer/');
}

// The page holding `path` (`a/b.md` gives `a.md`), or null at its side's top level.
String? parentOf(String path) {
  final name = path.replaceFirst(RegExp(r'\.md$'), '');
  final slash = name.lastIndexOf('/');
  return slash < 0 ? null : '${name.substring(0, slash)}.md';
}

// Whether `page` may move inside `parent` (null: the top level of `side`, the page's own when
// null): never into itself or its sub-pages, not where it already is, and never into or out
// of a space or a shared page (docs/03 §4, Moves).
bool canMoveTo(String page, String? parent, [String? side]) {
  final from = sideOf(page);
  final to = parent == null ? side ?? from : sideOf(parent);
  if (from != to && (_standsApart(from) || _standsApart(to))) return false;
  if (parent != null && isWithin(parent, page)) return false;
  if (parent == null && to != from) return true;
  final current = parentOf(page);
  return (current == null ? null : _slug(current)) != (parent == null ? null : _slug(parent));
}

// Where `path` is after `moves`: `path` itself if it did not move.
String movedPath(String path, List<MovedPage> moves) {
  for (final move in moves) {
    if (move.from == path) return move.to;
  }
  return path;
}

// `path` (or a row key) with `page` replaced by `back`, for pages within `page`; others as
// they are. Keeps or drops `.md` as `path` has it.
String rebased(String path, String page, String back) {
  if (!isWithin(path, page)) return path;
  final from = page.replaceFirst(RegExp(r'\.md$'), '');
  return back.replaceFirst(RegExp(r'\.md$'), '') + path.substring(from.length);
}

// Puts back what a page's Bin made the device forget, at `back`, where Undo restored it.
typedef PutBack = void Function(String back);
