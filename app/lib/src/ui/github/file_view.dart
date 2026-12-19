// One file of a repository (Phase D), read live: Markdown drawn as a page, other text in
// monospace with line numbers, an image shown (or why it can't be: a Git LFS pointer, or a file
// that won't decode), and a binary or oversized file said so with a link to github.com. Read only.
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../rust/api/github_code.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../layout.dart';
import '../kit/tokens.dart';
import 'code_parts.dart';
import 'diff_view.dart' show diffMono;
import 'markdown_text.dart';

class FileView extends StatelessWidget {
  const FileView({
    super.key,
    required this.workspace,
    required this.repo,
    required this.branch,
    required this.path,
  });

  final Workspace workspace;
  final String repo;
  final String branch;
  final String path;

  @override
  Widget build(BuildContext context) => Loaded<FileContent>(
    key: ValueKey('$repo@$branch:$path'),
    load: () => workspace.backend.github.file(repo, branch, path),
    reading: 'Reading $path',
    builder: (context, file) => _FileBody(workspace: workspace, file: file),
  );
}

class _FileBody extends StatelessWidget {
  const _FileBody({required this.workspace, required this.file});

  final Workspace workspace;
  final FileContent file;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.only(bottom: Space.sm),
          child: Wrap(
            spacing: Space.md,
            runSpacing: Space.xs,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Semantics(
                header: true,
                child: Text(
                  file.path,
                  style: diffMono(palette).copyWith(fontWeight: FontWeight.w600),
                ),
              ),
              Text(
                sizeWords(file.size),
                style: TextStyle(fontSize: Font.small, color: palette.muted),
              ),
              LabelButton('View on GitHub', onPressed: () => workspace.openOnGitHub(file.url)),
            ],
          ),
        ),
        Expanded(child: _content(context, palette)),
      ],
    );
  }

  Widget _content(BuildContext context, Palette palette) {
    final text = file.text;
    final bytes = file.bytes;
    return switch (file.kind) {
      'markdown' when text != null => SingleChildScrollView(
        padding: const EdgeInsets.only(bottom: viewBottomRoom),
        child: MarkdownText(workspace: workspace, markdown: text),
      ),
      'text' || 'markdown' => _Lines(text: text ?? ''),
      'image' when bytes != null && _lfsPointer(bytes) => _Aside(
        '${_name(file.path)} is stored with Git LFS, so only a pointer to it is in the '
        'repository. View it on GitHub.',
      ),
      'image' when bytes != null => Center(
        child: Semantics(
          image: true,
          label: file.path,
          child: Image.memory(
            bytes,
            fit: BoxFit.contain,
            // A damaged file or a format this device can't decode.
            errorBuilder: (_, _, _) => _Aside(
              'Can’t show ${_name(file.path)}. The file may be damaged or in a format this '
              'device can’t read. View it on GitHub.',
            ),
          ),
        ),
      ),
      'too_large' => _Aside('This file is over 1 MB, too large to show here.'),
      _ => _Aside('This is a binary file. It isn’t shown here.'),
    };
  }
}

String _name(String path) => path.split('/').last;

// A Git LFS pointer: a short text file that names the real file stored elsewhere.
final _lfsSpec = ascii.encode('version https://git-lfs.github.com/spec/');

bool _lfsPointer(Uint8List bytes) =>
    bytes.length < 1024 &&
    bytes.length >= _lfsSpec.length &&
    Iterable.generate(_lfsSpec.length).every((at) => bytes[at] == _lfsSpec[at]);

class _Aside extends StatelessWidget {
  const _Aside(this.words);

  final String words;

  @override
  Widget build(BuildContext context) => Align(
    alignment: Alignment.topLeft,
    child: Text(
      words,
      style: TextStyle(fontSize: Font.ui, color: Palette.of(context).muted),
    ),
  );
}

// Text with its line numbers, one row a line, so a long file costs a screenful.
class _Lines extends StatelessWidget {
  const _Lines({required this.text});

  final String text;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final lines = text.split('\n');
    // A final newline ends the last line rather than starting another.
    if (lines.length > 1 && lines.last.isEmpty) lines.removeLast();
    final gutter = '${lines.length}'.length * 8.0 + Space.lg;
    return SelectionArea(
      child: ListView.builder(
        padding: const EdgeInsets.only(bottom: viewBottomRoom),
        itemCount: lines.length,
        itemBuilder: (context, at) => Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            // The numbers stay out of what a drag copies.
            SelectionContainer.disabled(
              child: SizedBox(
                width: gutter,
                child: Padding(
                  padding: const EdgeInsets.only(right: Space.md),
                  child: Text(
                    '${at + 1}',
                    textAlign: TextAlign.right,
                    style: diffMono(palette, colour: palette.faint, size: Font.small),
                  ),
                ),
              ),
            ),
            Expanded(child: Text(lines[at].isEmpty ? ' ' : lines[at], style: diffMono(palette))),
          ],
        ),
      ),
    );
  }
}
