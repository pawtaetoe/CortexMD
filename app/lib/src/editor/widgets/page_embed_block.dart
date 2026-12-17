// A page embed, `![[page]]` or `![[page#Heading]]`: the page, or that heading's section,
// read only in a bordered block whose title opens it, capped in height with Show more.
// Rust resolves and cuts the section (vault-core) and parses it (md-codec); this draws
// md-codec's document with the editor's own rows. It reads again when its page changes
// (PageChanges), and only it rebuilds. A loop, too deep a nesting, a missing heading or a
// missing page shows a plain note instead; a missing page can be made from here.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../rust/api/app.dart';
import '../../rust/api/page_links.dart';
import '../../rust/api/review.dart';
import '../../ui/kit/flip_column.dart';
import '../../ui/keys.dart';
import '../../ui/kit/motion.dart';
import '../../ui/kit/pressable.dart';
import '../../ui/kit/tokens.dart';
import '../editor_controller.dart';
import '../model/document.dart';
import '../page_changes.dart';
import '../reveal_slide.dart';
import 'inline_look.dart';
import 'line_row.dart';

// The tallest an embed shows before Show more.
const embedCap = 320.0;
const _fade = 48.0;

class PageEmbedBlock extends StatefulWidget {
  const PageEmbedBlock({super.key, required this.editor, required this.src});

  // The editor of the page holding the embed.
  final EditorController editor;
  final String src;

  @override
  State<PageEmbedBlock> createState() => _PageEmbedBlockState();
}

class _PageEmbedBlockState extends State<PageEmbedBlock> {
  PageEmbed? _embed;
  // The embedded page's rows, read only.
  EditorController? _content;
  String? _failure;
  ValueListenable<int>? _watched;
  var _creating = false;
  var _reads = 0;

  @override
  void initState() {
    super.initState();
    _read();
  }

  @override
  void didUpdateWidget(PageEmbedBlock old) {
    super.didUpdateWidget(old);
    if (old.src != widget.src) _read();
  }

  @override
  void dispose() {
    _watched?.removeListener(_read);
    _content?.dispose();
    super.dispose();
  }

  // Reads the embed again; a newer read wins over one still running.
  Future<void> _read() async {
    final read = ++_reads;
    final editor = widget.editor;
    try {
      final embed = await editor.backend.pageEmbed(editor.pagePath, widget.src, editor.embedChain);
      if (!mounted || read != _reads) return;
      _watch(embed.path);
      _show(embed);
    } on Object catch (error) {
      if (!mounted || read != _reads) return;
      setState(() => _failure = error is BridgeError ? error.message : 'Try again.');
    }
  }

  // Listens for changes to `path` alone; none for a loop or too deep a nesting.
  void _watch(String path) {
    final next = path.isEmpty ? null : PageChanges.of(path);
    if (identical(next, _watched)) return;
    _watched?.removeListener(_read);
    _watched = next?..addListener(_read);
  }

  void _show(PageEmbed embed) {
    final old = _content;
    final json = embed.docJson;
    final editor = widget.editor;
    setState(() {
      _embed = embed;
      _failure = null;
      _content = json == null
          ? null
          : EditorController(
              document: EditorDocument.fromJson((jsonDecode(json) as Map).cast<String, Object?>()),
              backend: editor.backend,
              look: editor.look,
              pagePath: embed.path,
              onOpenPage: editor.onOpenPage,
              access: EditAccess.read,
              above: editor.embedChain,
            );
    });
    // Its rows let go of it as this frame unmounts them.
    if (old != null) WidgetsBinding.instance.addPostFrameCallback((_) => old.dispose());
  }

  void _open() {
    final embed = _embed;
    if (embed == null || embed.path.isEmpty) return;
    widget.editor.onOpenPage?.call(embed.path, embed.title, clickIntent());
  }

  Future<void> _create() async {
    final embed = _embed;
    if (embed == null || _creating) return;
    setState(() => _creating = true);
    try {
      final path = await widget.editor.backend.createNamedPage(embed.path);
      PageChanges.changed([path]);
    } on Object catch (error) {
      if (mounted) {
        setState(() => _failure = error is BridgeError ? error.message : 'Try again.');
      }
    } finally {
      if (mounted) setState(() => _creating = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final embed = _embed;
    final failure = _failure;
    if (failure != null) {
      return _Note(
        icon: Icons.error_outline,
        words: 'Couldn’t show this page. $failure',
        problem: true,
        action: ('Try again', _read),
      );
    }
    if (embed == null) return _Frame(palette: palette, child: const SizedBox(height: 56));
    final name = embed.title.isEmpty ? 'Untitled' : embed.title;
    return switch (embed.state) {
      EmbedState.shown => _Frame(
        palette: palette,
        label: 'Embedded page $name',
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _TitleLink(title: name, heading: embed.heading, onOpen: _open),
            const SizedBox(height: Space.xs),
            _Capped(
              key: ObjectKey(_content),
              child: EmbeddedRows(editor: _content!),
            ),
          ],
        ),
      ),
      EmbedState.noSection => _Note(
        icon: Icons.short_text,
        words: '“$name” has no heading “${embed.heading}”.',
        action: ('Open page', _open),
      ),
      EmbedState.missing => _Note(
        icon: Icons.link_off,
        words: 'Page not found: “$name”',
        problem: true,
        action: _creating ? null : ('Create page', _create),
      ),
      EmbedState.loop => _Note(
        icon: Icons.loop,
        words: '“$name” is already shown above, so it isn’t shown again here.',
      ),
      EmbedState.tooDeep => const _Note(
        icon: Icons.layers_outlined,
        words: 'This embed sits too deep inside other embeds to show here.',
      ),
    };
  }
}

// The embedded page's rows as the editor draws them, read only and without gutters.
// Public so render-scope tests can count its rebuilds.
class EmbeddedRows extends StatelessWidget {
  const EmbeddedRows({super.key, required this.editor});

  final EditorController editor;

  @override
  Widget build(BuildContext context) => EditorScope(
    editor: editor,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (var index = 0; index < editor.lineCount; index++)
          LineRow(key: ValueKey(editor.idAt(index)), editor: editor, lineId: editor.idAt(index)),
      ],
    ),
  );
}

// The bordered block an embed shows in.
class _Frame extends StatelessWidget {
  const _Frame({required this.palette, required this.child, this.label});

  final Palette palette;
  final Widget child;
  final String? label;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    label: label,
    child: Container(
      margin: const EdgeInsets.symmetric(vertical: Space.xs),
      padding: const EdgeInsets.fromLTRB(Space.lg, Space.sm, Space.lg, Space.md),
      decoration: BoxDecoration(
        border: Border.all(color: palette.border),
        borderRadius: BorderRadius.circular(Space.radius),
      ),
      child: child,
    ),
  );
}

// The embedded page's title, and its section's heading, as a link that opens it.
class _TitleLink extends StatelessWidget {
  const _TitleLink({required this.title, required this.heading, required this.onOpen});

  final String title;
  final String? heading;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final style = TextStyle(fontSize: Font.small, color: palette.muted);
    return Align(
      alignment: Alignment.centerLeft,
      child: Pressable(
        label: 'Open $title',
        onPressed: onOpen,
        padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.xxs),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(Icons.description_outlined, size: 14, color: palette.muted),
            const SizedBox(width: Space.xs),
            Flexible(
              child: Text(
                heading == null ? title : '$title › $heading',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: style.copyWith(color: palette.link),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

// Its child up to `embedCap` tall, fading out above Show more when taller; Show less
// puts the cap back.
class _Capped extends StatefulWidget {
  const _Capped({super.key, required this.child});

  final Widget child;

  @override
  State<_Capped> createState() => _CappedState();
}

class _CappedState extends State<_Capped> {
  var _overflows = false;
  var _open = false;

  bool _measured(ScrollMetricsNotification note) {
    final overflows = note.metrics.maxScrollExtent > 0;
    if (overflows != _overflows && !_open) setState(() => _overflows = overflows);
    return true;
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final capped = _overflows && !_open;
    // Opening takes the full height at once; Show less and the rows below slide down.
    return FlipColumn(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ConstrainedBox(
          constraints: BoxConstraints(maxHeight: _open ? double.infinity : embedCap),
          child: Stack(
            children: [
              NotificationListener<ScrollMetricsNotification>(
                onNotification: _measured,
                child: SingleChildScrollView(
                  physics: const NeverScrollableScrollPhysics(),
                  child: widget.child,
                ),
              ),
              if (capped)
                Positioned(
                  left: 0,
                  right: 0,
                  bottom: 0,
                  height: _fade,
                  child: IgnorePointer(
                    child: DecoratedBox(
                      decoration: BoxDecoration(
                        gradient: LinearGradient(
                          begin: Alignment.topCenter,
                          end: Alignment.bottomCenter,
                          colors: [palette.page.withAlpha(0), palette.page],
                        ),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
        if (_overflows || _open)
          Align(
            alignment: Alignment.centerLeft,
            child: Pressable(
              onPressed: () {
                if (!_open) {
                  RevealShift.grow(context);
                  LayoutMotion.arm();
                }
                setState(() => _open = !_open);
              },
              padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.xxs),
              child: Text(
                _open ? 'Show less' : 'Show more',
                style: TextStyle(fontSize: Font.small, color: palette.link),
              ),
            ),
          ),
      ],
    );
  }
}

// What an embed shows when it can't show its page: an icon, plain words, and one action.
class _Note extends StatelessWidget {
  const _Note({required this.icon, required this.words, this.problem = false, this.action});

  final IconData icon;
  final String words;
  final bool problem;
  final (String, VoidCallback)? action;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final action = this.action;
    return _Frame(
      palette: palette,
      child: Row(
        children: [
          Icon(icon, size: 16, color: problem ? palette.error : palette.muted),
          const SizedBox(width: Space.sm),
          Expanded(
            child: Text(
              words,
              style: TextStyle(fontSize: Font.ui, color: palette.muted),
            ),
          ),
          if (action != null)
            Pressable(
              onPressed: action.$2,
              child: Text(
                action.$1,
                style: TextStyle(fontSize: Font.ui, color: palette.link),
              ),
            ),
        ],
      ),
    );
  }
}
