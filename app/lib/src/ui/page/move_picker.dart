// Move to… (docs/03 §4, Moves; the React app's NotePicker): a search box over the pages the
// page may move inside, through app-core's search as the palette's, each with the pages
// holding it. Before anything is typed it lists every page it may go to, Top level first.
// ↑/↓ select, Enter moves, Esc closes.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../core/backend.dart';
import '../../state/page_paths.dart';
import '../../state/workspace.dart';
import '../layout.dart';
import '../popup.dart';
import '../selector.dart';
import '../tokens.dart';

const _rowExtent = 48.0;
const _shownRows = 8;

Future<void> showMovePicker(BuildContext context, Workspace workspace, String path) =>
    showPanel<void>(context, (context) => MovePicker(workspace: workspace, path: path));

// A place to move to: inside the page at `path`, or the top level of its side when null.
@immutable
class _Target {
  const _Target(this.path, this.title, this.hint);

  final String? path;
  final String title;
  final String hint;
}

class MovePicker extends StatefulWidget {
  const MovePicker({super.key, required this.workspace, required this.path});

  final Workspace workspace;
  final String path;

  @override
  State<MovePicker> createState() => _MovePickerState();
}

class _MovePickerState extends State<MovePicker> {
  final _query = TextEditingController();
  final _selected = ValueNotifier<int>(0);
  List<_Target> _targets = const [];
  String? _failure;
  var _asked = 0;

  Workspace get _workspace => widget.workspace;

  @override
  void initState() {
    super.initState();
    _targets = _everywhere();
  }

  @override
  void dispose() {
    _query.dispose();
    _selected.dispose();
    super.dispose();
  }

  bool _allowed(String path) => _workspace.writable(path) && canMoveTo(widget.path, path);

  // The titles of the pages holding `path`, outermost first, and its side while two show.
  String _hint(String path) {
    final holders = <String>[];
    for (var at = parentOf(path); at != null; at = parentOf(at)) {
      holders.insert(0, _workspace.sidebar.titleOf(at) ?? plainPath(at).split('/').last);
    }
    final sections = _workspace.sidebar.sections.value;
    final side = sections.length > 1 ? _workspace.sidebar.section(sideOf(path))?.name : null;
    return [?side, ...holders].join(' / ');
  }

  _Target? get _topLevel =>
      canMoveTo(widget.path, null) ? const _Target(null, 'Top level', 'Not inside any page') : null;

  List<_Target> _everywhere() => [
    ?_topLevel,
    for (final MapEntry(key: path, value: title) in _workspace.sidebar.pageTitles.entries)
      if (_allowed(path)) _Target(path, title.isEmpty ? 'Untitled' : title, _hint(path)),
  ];

  // Only the newest search's answer shows; a pending one keeps the last results.
  Future<void> _search(String query) async {
    final asked = ++_asked;
    final trimmed = query.trim();
    if (trimmed.isEmpty) {
      _show(_everywhere(), null);
      return;
    }
    final top = _topLevel;
    final typed = top != null && top.title.toLowerCase().startsWith(trimmed.toLowerCase());
    try {
      final hits = await _workspace.backend.search(trimmed);
      if (asked != _asked || !mounted) return;
      _show([
        if (typed) top,
        for (final hit in hits)
          if (_allowed(hit.path))
            _Target(hit.path, hit.title.isEmpty ? 'Untitled' : hit.title, _hint(hit.path)),
      ], null);
    } on Object catch (error) {
      if (asked == _asked && mounted) _show(const [], failureWords(error));
    }
  }

  void _show(List<_Target> targets, String? failure) {
    setState(() {
      _targets = targets;
      _failure = failure;
    });
    _selected.value = 0;
  }

  void _pick(_Target target) {
    Navigator.of(context).pop();
    _workspace.movePage(widget.path, parent: target.path);
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) return KeyEventResult.ignored;
    final count = _targets.length;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown when count > 0:
        _selected.value = (_selected.value + 1) % count;
      case LogicalKeyboardKey.arrowUp when count > 0:
        _selected.value = (_selected.value - 1) % count;
      case LogicalKeyboardKey.enter when count > 0:
        _pick(_targets[_selected.value.clamp(0, count - 1)]);
      case LogicalKeyboardKey.escape:
        Navigator.of(context).pop();
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final title = _workspace.sidebar.titleOf(widget.path) ?? 'the page';
    final words = TextStyle(fontSize: Font.ui, color: palette.muted);
    final notice = switch ((_failure, _targets.isEmpty)) {
      (final failure?, _) => Text(
        'Search failed. $failure',
        style: words.copyWith(color: palette.error),
      ),
      (_, true) => Text(
        _query.text.trim().isEmpty ? 'There’s no other page to move it into.' : 'No pages match.',
        style: words,
      ),
      _ => null,
    };
    return PanelCard(
      label: 'Move $title to',
      width: 480,
      child: Padding(
        padding: const EdgeInsets.all(Space.lg),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading('Move “$title” to', onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.sm),
            Focus(
              onKeyEvent: _key,
              child: TextField(
                controller: _query,
                autofocus: true,
                onChanged: _search,
                textInputAction: TextInputAction.search,
                style: TextStyle(fontSize: Font.body, color: palette.text),
                decoration: InputDecoration(
                  isDense: true,
                  hintText: 'Find a page by name',
                  hintStyle: TextStyle(color: palette.faint),
                  prefixIcon: Icon(Icons.search, size: 18, color: palette.muted),
                ),
              ),
            ),
            const SizedBox(height: Space.sm),
            if (notice != null)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: Space.md),
                child: Semantics(liveRegion: true, child: notice),
              ),
            if (_targets.isNotEmpty)
              // A phone's sheet gives the list the rest of the screen.
              Flexible(
                child: ConstrainedBox(
                  constraints: BoxConstraints(
                    maxHeight: isPhone(context) ? double.infinity : _rowExtent * _shownRows,
                  ),
                  child: ListView.builder(
                    shrinkWrap: true,
                    itemExtent: _rowExtent,
                    itemCount: _targets.length,
                    itemBuilder: (context, index) => ValueSelector<int, bool>(
                      listenable: _selected,
                      select: (selected) => selected == index,
                      builder: (context, selected, _) => _TargetRow(
                        target: _targets[index],
                        selected: selected,
                        onTap: () => _pick(_targets[index]),
                      ),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

class _TargetRow extends StatelessWidget {
  const _TargetRow({required this.target, required this.selected, required this.onTap});

  final _Target target;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      button: true,
      selected: selected,
      label: 'Move inside ${target.title}',
      excludeSemantics: true,
      child: GestureDetector(
        onTap: onTap,
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 10),
          decoration: BoxDecoration(
            color: selected ? palette.codeFill : null,
            borderRadius: BorderRadius.circular(Space.radius),
          ),
          child: Row(
            children: [
              Icon(
                target.path == null ? Icons.vertical_align_top : Icons.description_outlined,
                size: 16,
                color: palette.muted,
              ),
              const SizedBox(width: Space.md),
              Expanded(
                child: Column(
                  mainAxisAlignment: MainAxisAlignment.center,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      target.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: Font.ui,
                        fontWeight: FontWeight.w500,
                        color: palette.text,
                      ),
                    ),
                    if (target.hint.isNotEmpty)
                      Text(
                        target.hint,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(fontSize: Font.small, color: palette.muted),
                      ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
