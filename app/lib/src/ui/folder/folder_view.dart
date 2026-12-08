// A page's sub-pages as a Table or a Kanban board (docs/03 §4 item 3): filtered by any text,
// sorted by a column, grouped by a select property, and edited in place. Each row and card
// opens its page. Sorting or filtering redraws the rows; an edit redraws its row.
import 'dart:async';

import 'package:flutter/material.dart';

import '../../folder/folder_rows.dart';
import '../../state/folder_state.dart';
import '../../state/page_views.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../choice_strip.dart';
import '../layout.dart';
import '../popup.dart';
import '../pressable.dart';
import '../tokens.dart';
import 'folder_board.dart';
import 'folder_table.dart';

class FolderView extends StatefulWidget {
  const FolderView({
    super.key,
    required this.workspace,
    required this.path,
    required this.title,
    required this.view,
  });

  final Workspace workspace;
  final String path;
  final String title;
  final PageMode view;

  @override
  State<FolderView> createState() => _FolderViewState();
}

class _FolderViewState extends State<FolderView> {
  late final _folder = FolderState(widget.workspace.backend, widget.path);
  late final StreamSubscription<List<String>> _changes;
  final _filter = TextEditingController();

  @override
  void initState() {
    super.initState();
    unawaited(_folder.load());
    _changes = widget.workspace.vaultChanges.listen(_folder.changed);
    _filter.addListener(() => _folder.filter.value = _filter.text);
  }

  @override
  void dispose() {
    _changes.cancel();
    _filter.dispose();
    _folder.dispose();
    super.dispose();
  }

  void _open(FolderRow row) => widget.workspace.openPage(row.path, row.title);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: '${widget.title}, ${widget.view == PageMode.table ? 'table' : 'board'}',
      child: Padding(
        padding: EdgeInsets.fromLTRB(viewSide(context), 56, viewSide(context), Space.lg),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Semantics(
              header: true,
              child: Text(
                widget.title.isEmpty ? 'Untitled' : widget.title,
                style: TextStyle(
                  fontSize: Font.title,
                  fontWeight: FontWeight.w600,
                  height: 1.2,
                  letterSpacing: -0.6,
                  color: palette.text,
                ),
              ),
            ),
            const SizedBox(height: Space.lg),
            _Toolbar(
              workspace: widget.workspace,
              path: widget.path,
              view: widget.view,
              folder: _folder,
              filter: _filter,
            ),
            ValueListenableBuilder<String?>(
              valueListenable: _folder.failure,
              builder: (context, failure, _) => failure == null
                  ? const SizedBox(height: Space.md)
                  : Padding(
                      padding: const EdgeInsets.symmetric(vertical: Space.sm),
                      child: Semantics(
                        liveRegion: true,
                        child: Text(
                          failure,
                          style: TextStyle(fontSize: Font.ui, color: palette.error),
                        ),
                      ),
                    ),
            ),
            Expanded(
              child: ValueListenableBuilder<FolderStatus>(
                valueListenable: _folder.status,
                builder: (context, status, _) => switch (status) {
                  FolderStatus.loading => const SizedBox.shrink(),
                  FolderStatus.failed => _Failed(folder: _folder),
                  FolderStatus.ready => ValueListenableBuilder<List<FolderRow>>(
                    valueListenable: _folder.rows,
                    builder: (context, rows, _) => rows.isEmpty
                        ? _Empty(workspace: widget.workspace, path: widget.path)
                        : widget.view == PageMode.table
                        ? FolderTable(folder: _folder, onOpen: _open)
                        : FolderBoard(folder: _folder, onOpen: _open),
                  ),
                },
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _Toolbar extends StatelessWidget {
  const _Toolbar({
    required this.workspace,
    required this.path,
    required this.view,
    required this.folder,
    required this.filter,
  });

  final Workspace workspace;
  final String path;
  final PageMode view;
  final FolderState folder;
  final TextEditingController filter;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    OutlineInputBorder border(Color colour) => OutlineInputBorder(
      borderRadius: BorderRadius.circular(Space.radiusSm),
      borderSide: BorderSide(color: colour),
    );
    return Row(
      children: [
        ChoiceStrip<PageMode>(
          label: 'Show the page as',
          values: PageMode.values,
          nameOf: pageViewName,
          chosen: view,
          onChosen: (chosen) => workspace.views.set(path, chosen),
        ),
        const SizedBox(width: Space.md),
        SizedBox(
          width: 220,
          child: TextField(
            controller: filter,
            style: TextStyle(fontSize: Font.ui, color: palette.text),
            decoration: InputDecoration(
              isDense: true,
              hintText: 'Filter',
              hintStyle: TextStyle(color: palette.faint),
              prefixIcon: Icon(Icons.filter_list, size: 16, color: palette.faint),
              prefixIconConstraints: const BoxConstraints(minWidth: 32),
              filled: true,
              fillColor: palette.raised,
              contentPadding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: 8),
              enabledBorder: border(palette.border),
              focusedBorder: border(palette.focus),
            ),
          ),
        ),
        const Spacer(),
        if (view == PageMode.kanban)
          ListenableBuilder(
            listenable: Listenable.merge([folder.group, folder.rows]),
            builder: (context, _) => Builder(
              builder: (button) => LabelButton(
                'Group by ${columnLabel(folder.group.value)}',
                onPressed: () => showMenuFrom(button, [
                  for (final key in groupKeys(folder.rows.value))
                    MenuEntry(
                      columnLabel(key),
                      () => folder.group.value = key,
                      checked: key == folder.group.value,
                    ),
                ]),
              ),
            ),
          ),
      ],
    );
  }
}

String pageViewName(PageMode view) => switch (view) {
  PageMode.document => 'Document',
  PageMode.table => 'Table',
  PageMode.kanban => 'Kanban',
};

class _Empty extends StatelessWidget {
  const _Empty({required this.workspace, required this.path});

  final Workspace workspace;
  final String path;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Align(
      alignment: Alignment.topLeft,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'No sub-pages yet. Their properties show here as rows and cards.',
            style: TextStyle(fontSize: Font.ui, color: palette.muted),
          ),
          const SizedBox(height: Space.sm),
          LabelButton(
            'Show the document',
            onPressed: () => workspace.views.set(path, PageMode.document),
          ),
        ],
      ),
    );
  }
}

class _Failed extends StatelessWidget {
  const _Failed({required this.folder});

  final FolderState folder;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Align(
      alignment: Alignment.topLeft,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Couldn’t list the sub-pages. ${folder.readFailure}',
            style: TextStyle(fontSize: Font.ui, color: palette.error),
          ),
          const SizedBox(height: Space.sm),
          Pressable(
            onPressed: folder.load,
            child: Text(
              'Try again',
              style: TextStyle(fontSize: Font.ui, color: palette.link),
            ),
          ),
        ],
      ),
    );
  }
}
