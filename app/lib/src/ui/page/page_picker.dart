// A page chosen by name (the React app's NotePicker): a search box over the pages through
// app-core's search, as the palette's, each with the pages holding it. Before anything is
// typed it lists every page it may choose. ↑/↓ select, Enter chooses, Esc closes. Move to…
// and a relation property's "Link a page" both choose here.
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../core/backend.dart';
import '../../state/workspace.dart';
import '../layout.dart';
import '../kit/chosen_row.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../kit/tokens.dart';

const _minRowExtent = 48.0;
const _shownRows = 8;
const _lineHeight = 1.43;

// A row's height: its two lines at the reader's text size, never under a finger's.
double _rowExtent(BuildContext context) {
  final scaler = MediaQuery.textScalerOf(context);
  final lines = (scaler.scale(Font.ui) + scaler.scale(Font.small)) * _lineHeight;
  return math.max(_minRowExtent, lines + Space.snug);
}

// A page to choose; `path` null for a choice that is no page (Move to…'s Top level).
@immutable
class PickedPage {
  const PickedPage(this.path, this.title, this.hint);

  final String? path;
  final String title;
  final String hint;
}

// Asks for a page among those `allowed` keeps; the one chosen, or null when closed.
Future<PickedPage?> showPagePicker(
  BuildContext context,
  Workspace workspace, {
  required String heading,
  required String action,
  required bool Function(String path) allowed,
  PickedPage? first,
  String nothing = 'There’s no page to choose.',
}) => showPanel<PickedPage>(
  context,
  (context) => PagePicker(
    workspace: workspace,
    heading: heading,
    action: action,
    allowed: allowed,
    first: first,
    nothing: nothing,
  ),
);

class PagePicker extends StatefulWidget {
  const PagePicker({
    super.key,
    required this.workspace,
    required this.heading,
    required this.action,
    required this.allowed,
    this.first,
    this.nothing = 'There’s no page to choose.',
  });

  final Workspace workspace;
  final String heading;
  // What choosing a row does, for screen readers: "Move inside", "Link".
  final String action;
  final bool Function(String path) allowed;
  // A choice listed before the pages, and while its title starts what is typed.
  final PickedPage? first;
  // What shows with nothing to choose before anything is typed.
  final String nothing;

  @override
  State<PagePicker> createState() => _PagePickerState();
}

class _PagePickerState extends State<PagePicker> {
  final _query = TextEditingController();
  // The highlighted row; -1 once the one the arrows chose has left the list.
  final _selected = ValueNotifier<int>(0);
  final _scroll = ScrollController();
  List<PickedPage> _pages = const [];
  String? _failure;
  var _asked = 0;
  // A search is out, so the pages listed are the last query's.
  var _pending = false;
  // Enter pressed meanwhile: chooses once the search answers.
  var _queued = false;

  Workspace get _workspace => widget.workspace;

  @override
  void initState() {
    super.initState();
    _pages = _everywhere();
  }

  @override
  void dispose() {
    _query.dispose();
    _selected.dispose();
    _scroll.dispose();
    super.dispose();
  }

  String _hint(String path) => _workspace.sidebar.placeOf(path);

  List<PickedPage> _everywhere() => [
    ?widget.first,
    for (final MapEntry(key: path, value: title) in _workspace.sidebar.pageTitles.entries)
      if (widget.allowed(path)) PickedPage(path, title.isEmpty ? 'Untitled' : title, _hint(path)),
  ];

  // Only the newest search's answer shows; a pending one keeps the last results.
  Future<void> _search(String query) async {
    final asked = ++_asked;
    // Typing again forgets an Enter waiting on the last query, and the row chosen in it.
    _queued = false;
    _selected.value = 0;
    final trimmed = query.trim();
    if (trimmed.isEmpty) {
      _show(_everywhere(), null);
      return;
    }
    _pending = true;
    final first = widget.first;
    final typed = first != null && first.title.toLowerCase().startsWith(trimmed.toLowerCase());
    try {
      final hits = await _workspace.backend.search(trimmed);
      if (asked != _asked || !mounted) return;
      _show([
        if (typed) first,
        for (final hit in hits)
          if (widget.allowed(hit.path))
            PickedPage(hit.path, hit.title.isEmpty ? 'Untitled' : hit.title, _hint(hit.path)),
      ], null);
    } on Object catch (error) {
      if (asked == _asked && mounted) _show(const [], failureWords(error));
    }
  }

  // The row the arrows chose stays the same page, wherever it now is; the first one, as nobody
  // chose it, stays the first. Then an Enter that waited chooses it.
  void _show(List<PickedPage> pages, String? failure) {
    final at = _selected.value;
    final chosen = at > 0 ? _pages[at].path : null;
    setState(() {
      _pages = pages;
      _failure = failure;
      _pending = false;
    });
    if (at > 0) _selected.value = pages.indexWhere((page) => page.path == chosen);
    // After the frame, so the new rows are laid out.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _reveal();
    });
    if (!_queued) return;
    _queued = false;
    // Closed meanwhile, the picker still shows as it fades.
    if (ModalRoute.of(context)?.isCurrent ?? false) _choose();
  }

  void _pick(PickedPage page) => Navigator.of(context).pop(page);

  // Picks the highlighted page; while a search is out, once it answers.
  void _choose() {
    final at = _selected.value;
    if (_pending) {
      _queued = true;
    } else if (at >= 0 && at < _pages.length) {
      _pick(_pages[at]);
    }
  }

  void _moveTo(int index) {
    _selected.value = index;
    _reveal();
    sayChosen(context, _pages[index].title, index, _pages.length);
  }

  // Scrolls just far enough to show the highlighted row whole.
  void _reveal() {
    final at = _selected.value;
    if (at < 0 || !_scroll.hasClients) return;
    final extent = _rowExtent(context);
    final position = _scroll.position;
    final top = at * extent;
    final bottom = top + extent;
    final target = math.min(top, math.max(position.pixels, bottom - position.viewportDimension));
    if (target != position.pixels) _scroll.jumpTo(target);
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) return KeyEventResult.ignored;
    final count = _pages.length;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown when count > 0:
        _moveTo((_selected.value + 1) % count);
      case LogicalKeyboardKey.arrowUp when count > 0:
        _moveTo(_selected.value < 0 ? count - 1 : (_selected.value - 1) % count);
      case LogicalKeyboardKey.enter when count > 0 || _pending:
        _choose();
      case LogicalKeyboardKey.escape:
        Navigator.of(context).pop();
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final rowExtent = _rowExtent(context);
    return PanelCard(
      label: widget.heading,
      width: 480,
      scrolls: false,
      child: Padding(
        padding: const EdgeInsets.all(Space.lg),
        child: LayoutBuilder(
          builder: (context, room) => Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              // Scrolls by itself where a keyboard leaves less room than it needs.
              ConstrainedBox(
                constraints: BoxConstraints(maxHeight: room.maxHeight),
                child: SingleChildScrollView(child: _head(context)),
              ),
              if (_pages.isNotEmpty)
                // A phone's sheet gives the list the rest of the screen.
                Flexible(
                  child: ConstrainedBox(
                    constraints: BoxConstraints(
                      maxHeight: isPhone(context) ? double.infinity : rowExtent * _shownRows,
                    ),
                    child: ListView.builder(
                      controller: _scroll,
                      shrinkWrap: true,
                      itemExtent: rowExtent,
                      itemCount: _pages.length,
                      itemBuilder: (context, index) => ValueSelector<int, bool>(
                        listenable: _selected,
                        select: (selected) => selected == index,
                        builder: (context, selected, _) => ChosenBar(
                          chosen: selected,
                          child: _PageRow(
                            page: _pages[index],
                            action: widget.action,
                            selected: selected,
                            onTap: () => _pick(_pages[index]),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }

  // The heading, the search box and what the search says.
  Widget _head(BuildContext context) {
    final palette = Palette.of(context);
    final words = TextStyle(fontSize: Font.ui, color: palette.muted);
    final notice = switch ((_failure, _pages.isEmpty)) {
      (final failure?, _) => Text(
        'Search failed. $failure',
        style: words.copyWith(color: palette.error),
      ),
      (_, true) => Text(
        _query.text.trim().isEmpty ? widget.nothing : 'No pages match.',
        style: words,
      ),
      _ => null,
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        PanelHeading(widget.heading, onClose: () => Navigator.of(context).pop()),
        const SizedBox(height: Space.sm),
        Focus(
          onKeyEvent: _key,
          skipTraversal: true,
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
      ],
    );
  }
}

class _PageRow extends StatelessWidget {
  const _PageRow({
    required this.page,
    required this.action,
    required this.selected,
    required this.onTap,
  });

  final PickedPage page;
  final String action;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    // The arrow keys move `selected` from the search field; Tab reaches the rows as well.
    return Pressable(
      onPressed: onTap,
      label: '$action ${page.title}',
      selected: selected,
      radius: Space.radius,
      padding: const EdgeInsets.symmetric(horizontal: Space.snug),
      child: ExcludeSemantics(
        child: Row(
          children: [
            Icon(
              page.path == null ? Icons.vertical_align_top : Icons.description_outlined,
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
                    page.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: Font.ui,
                      height: _lineHeight,
                      fontWeight: FontWeight.w500,
                      color: palette.text,
                    ),
                  ),
                  if (page.hint.isNotEmpty)
                    Text(
                      page.hint,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: Font.small,
                        height: _lineHeight,
                        color: palette.muted,
                      ),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
