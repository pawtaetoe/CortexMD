// The views a tab shows besides a page: New tab, Settings (a placeholder until its
// sections move over) and the Bin.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/app.dart';
import '../pressable.dart';
import '../tokens.dart';

class _ViewColumn extends StatelessWidget {
  const _ViewColumn({required this.title, required this.children});

  final String title;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return LayoutBuilder(
      builder: (context, constraints) {
        final side = ((constraints.maxWidth - Space.noteWidth) / 2).clamp(
          Space.xxl,
          double.infinity,
        );
        return ListView(
          padding: EdgeInsets.fromLTRB(side, 56, side, 120),
          children: [
            Semantics(
              header: true,
              child: Text(
                title,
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
            ...children,
          ],
        );
      },
    );
  }
}

TextStyle _words(Palette palette) =>
    TextStyle(fontSize: Font.body, height: Font.bodyHeight, color: palette.muted);

class NewTabView extends StatelessWidget {
  const NewTabView({super.key});

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return _ViewColumn(
      title: 'New tab',
      children: [
        Text('Open a page from the sidebar, or search with Ctrl+K.', style: _words(palette)),
      ],
    );
  }
}

class SettingsView extends StatelessWidget {
  const SettingsView({super.key});

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return _ViewColumn(
      title: 'Settings',
      children: [
        Text(
          'Appearance, Server, Peers, GitHub and Agent access move here next. '
          'Until then, change them in the CortexMD desktop app.',
          style: _words(palette),
        ),
      ],
    );
  }
}

// The Local side's Bin: what was deleted, newest first.
class BinView extends StatefulWidget {
  const BinView({super.key, required this.backend});

  final Backend backend;

  @override
  State<BinView> createState() => _BinViewState();
}

class _BinViewState extends State<BinView> {
  late Future<List<BinEntry>> _binned = widget.backend.bin();

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return FutureBuilder<List<BinEntry>>(
      future: _binned,
      builder: (context, snapshot) {
        final List<Widget> body;
        if (snapshot.hasError) {
          body = [
            Text(
              'Couldn’t read the Bin. ${failureWords(snapshot.error!)}',
              style: _words(palette).copyWith(color: palette.error),
            ),
            const SizedBox(height: Space.sm),
            Align(
              alignment: Alignment.centerLeft,
              child: Pressable(
                onPressed: () => setState(() => _binned = widget.backend.bin()),
                child: Text(
                  'Try again',
                  style: TextStyle(fontSize: Font.ui, color: palette.link),
                ),
              ),
            ),
          ];
        } else if (!snapshot.hasData) {
          body = const [];
        } else if (snapshot.data!.isEmpty) {
          body = [Text('The Bin is empty. Pages you delete wait here.', style: _words(palette))];
        } else {
          body = [for (final item in snapshot.data!) _BinRow(item: item)];
        }
        return _ViewColumn(title: 'Bin', children: body);
      },
    );
  }
}

class _BinRow extends StatelessWidget {
  const _BinRow({required this.item});

  final BinEntry item;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final when = DateTime.fromMillisecondsSinceEpoch(item.binnedAt * 1000);
    final date = MaterialLocalizations.of(context).formatMediumDate(when);
    final inside = switch (item.subPages) {
      0 => '',
      1 => ', with its sub-page',
      final count => ', with its $count sub-pages',
    };
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.sm),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            item.title,
            style: TextStyle(fontSize: Font.body, color: palette.text),
          ),
          Text(
            'Deleted $date$inside',
            style: TextStyle(fontSize: Font.small, color: palette.muted),
          ),
        ],
      ),
    );
  }
}
