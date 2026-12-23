// The Gallery: a card per sub-page with its first image (or its cover), or the start of its
// text when it has none, then its title and the properties the view shows. A card opens its
// page; a relation's chips open theirs.
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';

import '../../editor/editor_backend.dart';
import '../../editor/image_files.dart';
import '../../editor/widgets/embed_block.dart';
import '../../folder/folder_rows.dart';
import '../../folder/saved_views.dart';
import '../../rust/api/app.dart';
import '../../state/folder_state.dart';
import '../kit/list_motion.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'folder_table.dart';
import 'property_value.dart';
import 'relation_picker.dart';

const _cardWidth = 240.0;
const _pictureHeight = 132.0;
// A title's or property's line at the normal text size.
const _textLine = 20.0;

class FolderGallery extends StatefulWidget {
  const FolderGallery({
    super.key,
    required this.folder,
    required this.links,
    required this.backend,
  });

  final FolderState folder;
  final FolderLinks links;
  final EditorBackend backend;

  @override
  State<FolderGallery> createState() => _FolderGalleryState();
}

class _FolderGalleryState extends State<FolderGallery> {
  // A re-sorted card slides from its old cell; one new to the gallery fades in. Cells are
  // positioned by index, so no heights are needed.
  final _motion = ListMotion(extentOf: (_) => 0);

  FolderState get folder => widget.folder;
  FolderLinks get links => widget.links;
  EditorBackend get backend => widget.backend;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([folder.rows, folder.view, folder.properties, folder.definitions]),
    builder: (context, _) {
      final rows = folder.rows.value;
      _motion.update({
        '': [for (final row in rows) row.path],
      });
      if (rows.isEmpty) return const NoMatches();
      final shown = shownKeys(folder.view.value, folder.properties.value);
      return LayoutBuilder(
        builder: (context, constraints) {
          final across = (constraints.maxWidth / (_cardWidth + Space.md)).floor().clamp(1, 8);
          // The title's line, a line per property shown, and a margin under them; a line grows
          // with the reader's text size, and the grid keeps one fixed extent.
          final line = MediaQuery.textScalerOf(context).scale(_textLine);
          final textHeight = Space.sm + line + Space.md + shown.length * (Space.xs + line);
          final cell = Size(
            (constraints.maxWidth + Space.md) / across,
            _pictureHeight + textHeight + Space.md,
          );
          Offset from(ItemMove move) => Offset(
            (move.was % across - move.now % across) * cell.width,
            (move.was ~/ across - move.now ~/ across) * cell.height,
          );
          return GridView.builder(
            padding: const EdgeInsets.only(bottom: Space.lg),
            gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
              crossAxisCount: across,
              mainAxisSpacing: Space.md,
              crossAxisSpacing: Space.md,
              mainAxisExtent: _pictureHeight + textHeight,
            ),
            itemCount: rows.length,
            itemBuilder: (context, index) => MotionItem(
              key: ValueKey(rows[index].path),
              motion: _motion,
              list: '',
              id: rows[index].path,
              offsetOf: from,
              child: _Card(
                row: rows[index],
                shown: shown,
                folder: folder,
                links: links,
                backend: backend,
              ),
            ),
          );
        },
      );
    },
  );
}

class _Card extends StatelessWidget {
  const _Card({
    required this.row,
    required this.shown,
    required this.folder,
    required this.links,
    required this.backend,
  });

  final FolderRow row;
  final List<String> shown;
  final FolderState folder;
  final FolderLinks links;
  final EditorBackend backend;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final title = row.title.isEmpty ? 'Untitled' : row.title;
    return Container(
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        color: palette.raised,
        borderRadius: BorderRadius.circular(Space.radius),
        border: Border.all(color: palette.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Pressable(
            onPressed: () => links.openRow(row),
            label: 'Open $title',
            radius: 0,
            padding: EdgeInsets.zero,
            child: ExcludeSemantics(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  SizedBox(
                    height: _pictureHeight,
                    child: _Picture(row: row, backend: backend),
                  ),
                  Divider(height: 1, thickness: 1, color: palette.border),
                  Padding(
                    padding: const EdgeInsets.fromLTRB(Space.md, Space.sm, Space.md, 0),
                    child: Text(
                      row.icon == null ? title : '${row.icon} $title',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: Font.ui,
                        fontWeight: FontWeight.w600,
                        color: palette.text,
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
          for (final key in shown)
            Padding(
              padding: const EdgeInsets.fromLTRB(Space.md, Space.xs, Space.md, 0),
              child: ConstrainedBox(
                constraints: BoxConstraints(
                  minHeight: MediaQuery.textScalerOf(context).scale(_textLine),
                ),
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: cellText(row.properties[key]).isEmpty
                      ? const SizedBox.shrink()
                      : ClipRect(
                          child: PropertyValue(
                            row: row,
                            name: key,
                            onOpen: links.openPage,
                            defined: folder.schema.of(key),
                          ),
                        ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

// The card's picture: the page's image, else its text's start, faint.
class _Picture extends StatelessWidget {
  const _Picture({required this.row, required this.backend});

  final FolderRow row;
  final EditorBackend backend;

  @override
  Widget build(BuildContext context) {
    final image = row.image;
    if (image == null) return _Excerpt(text: row.excerpt);
    return FutureBuilder<Attachment>(
      future: EmbedLookups.find(backend, row.path, image),
      builder: (context, found) {
        final file = found.data;
        if (file == null) {
          return found.hasError ? _Excerpt(text: row.excerpt) : const SizedBox.shrink();
        }
        if (isSvgFile(image)) {
          return SvgPicture.file(
            File(file.path),
            fit: BoxFit.cover,
            errorBuilder: (context, _, _) => _Excerpt(text: row.excerpt),
          );
        }
        final ratio = MediaQuery.devicePixelRatioOf(context);
        return Image.file(
          File(file.path),
          fit: BoxFit.cover,
          cacheWidth: (_cardWidth * 1.5 * ratio).round(),
          errorBuilder: (context, _, _) => _Excerpt(text: row.excerpt),
        );
      },
    );
  }
}

class _Excerpt extends StatelessWidget {
  const _Excerpt({required this.text});

  final String? text;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ColoredBox(
      color: palette.codeFill,
      child: Padding(
        padding: const EdgeInsets.all(Space.md),
        child: Text(
          text ?? '',
          maxLines: 6,
          overflow: TextOverflow.fade,
          style: TextStyle(fontSize: Font.small, height: 1.45, color: palette.muted),
        ),
      ),
    );
  }
}
