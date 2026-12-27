// A side's Bin (docs/03 §4 item 12): what was deleted, newest first, each with Restore and
// Delete forever, the second behind a confirmation. While more than one side shows, a strip
// switches between their Bins.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/app.dart';
import '../../rust/api/tree.dart';
import '../../state/sidebar_state.dart';
import '../../state/tabs_state.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/choice_strip.dart';
import '../confirm.dart';
import '../kit/pressable.dart';
import '../kit/skeleton.dart';
import '../kit/tokens.dart';
import 'simple_views.dart';

class BinView extends StatefulWidget {
  const BinView({super.key, required this.workspace, required this.side});

  final Workspace workspace;
  final String side;

  @override
  State<BinView> createState() => _BinViewState();
}

class _BinViewState extends State<BinView> {
  late Future<List<BinEntry>> _binned = _read();
  // Items restored or deleted while shown; they leave the list at once.
  final _gone = <int>{};
  final _busy = <int>{};
  // The items shown, newest first.
  var _listed = const <BinEntry>[];
  // Each item's Restore and Delete forever, so the focus can go on to the next row's.
  final _buttons = <int, _RowButtons>{};

  Workspace get _workspace => widget.workspace;

  _RowButtons _buttonsOf(BinEntry item) => _buttons.putIfAbsent(item.id, _RowButtons.new);

  @override
  void dispose() {
    for (final buttons in _buttons.values) {
      buttons.dispose();
    }
    super.dispose();
  }

  Future<List<BinEntry>> _read() => _workspace.backend.bin(widget.side);

  @override
  void didUpdateWidget(BinView old) {
    super.didUpdateWidget(old);
    if (old.side != widget.side) _reload();
  }

  void _reload() => setState(() {
    _gone.clear();
    _binned = _read();
  });

  Future<void> _restore(BinEntry item) async {
    setState(() => _busy.add(item.id));
    _answered(item, done: await _workspace.restoreFromBin(widget.side, item));
  }

  // Takes the item's row out when `done`, else gives its buttons back.
  void _answered(BinEntry item, {required bool done}) {
    if (!mounted) return;
    if (done) _passFocusOn(item);
    setState(() => done ? _gone.add(item.id) : _busy.remove(item.id));
  }

  // Before the item's row goes: the focus it has goes to the same button of the next row, else
  // of the one before, else to the control before the list.
  void _passFocusOn(BinEntry item) {
    final from = _buttonsOf(item);
    if (!from.restore.hasFocus && !from.forget.hasFocus) return;
    final at = _listed.indexWhere((each) => each.id == item.id);
    final near = _listed.elementAtOrNull(at + 1) ?? (at > 0 ? _listed[at - 1] : null);
    if (near == null) {
      from.restore
        ..requestFocus()
        ..previousFocus();
      return;
    }
    final to = _buttonsOf(near);
    (from.restore.hasFocus ? to.restore : to.forget).requestFocus();
  }

  Future<void> _forget(BinEntry item) async {
    final sure = await confirm(
      context,
      title: 'Delete ${item.title} forever?',
      body: item.subPages == 0
          ? 'It can’t be brought back after this.'
          : 'It and its sub-pages can’t be brought back after this.',
      action: 'Delete forever',
    );
    if (!sure || !mounted) return;
    setState(() => _busy.add(item.id));
    _answered(item, done: await _workspace.deleteForever(widget.side, item));
  }

  // The sides that have a Bin: Local, Server and the spaces.
  List<Section> _sides(List<Section> sections) =>
      sections.where((section) => section.kind != SideKind.shared && section.writable).toList();

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<List<Section>>(
      valueListenable: _workspace.sidebar.sections,
      builder: (context, sections, _) {
        final sides = _sides(sections);
        final chosen = sides.where((section) => section.id == widget.side).firstOrNull;
        return FutureBuilder<List<BinEntry>>(
          future: _binned,
          builder: (context, snapshot) => ViewColumn(
            title: sides.length > 1 && chosen != null ? 'Bin in ${chosen.name}' : 'Bin',
            trailing: sides.length > 1 && chosen != null
                ? ChoiceStrip<Section>(
                    label: 'Which side’s Bin',
                    values: sides,
                    nameOf: (section) => section.name,
                    chosen: chosen,
                    onChosen: (section) => _workspace.tabs.show(BinTarget(section.id)),
                    scrolls: true,
                  )
                : null,
            children: _body(palette, snapshot),
          ),
        );
      },
    );
  }

  List<Widget> _body(Palette palette, AsyncSnapshot<List<BinEntry>> snapshot) {
    if (firstRead(snapshot)) return const [Skeleton(label: 'Reading the Bin')];
    if (snapshot.hasError) {
      return [
        Text(
          'Couldn’t read the Bin. ${failureWords(snapshot.error!)}',
          style: viewWords(palette).copyWith(color: palette.error),
        ),
        const SizedBox(height: Space.sm),
        Align(
          alignment: Alignment.centerLeft,
          child: Pressable(
            onPressed: _reload,
            child: Text(
              'Try again',
              style: TextStyle(fontSize: Font.ui, color: palette.link),
            ),
          ),
        ),
      ];
    }
    final items = _listed = [
      for (final item in snapshot.data!)
        if (!_gone.contains(item.id)) item,
    ];
    if (items.isEmpty) {
      return [
        Text('The Bin is empty. Deleted pages wait here for 30 days.', style: viewWords(palette)),
      ];
    }
    return [
      Text(
        'Pages stay here for 30 days, then are deleted for good. Restore puts a page back where it was.',
        style: TextStyle(fontSize: Font.ui, color: palette.muted),
      ),
      const SizedBox(height: Space.md),
      for (final item in items)
        _BinRow(
          key: ValueKey(item.id),
          item: item,
          busy: _busy.contains(item.id),
          buttons: _buttonsOf(item),
          onRestore: () => _restore(item),
          onForget: () => _forget(item),
        ),
    ];
  }
}

// The focus of a row's two buttons.
class _RowButtons {
  final restore = FocusNode(debugLabel: 'Restore');
  final forget = FocusNode(debugLabel: 'Delete forever');

  void dispose() {
    restore.dispose();
    forget.dispose();
  }
}

class _BinRow extends StatelessWidget {
  const _BinRow({
    super.key,
    required this.item,
    required this.busy,
    required this.buttons,
    required this.onRestore,
    required this.onForget,
  });

  final BinEntry item;
  final bool busy;
  final _RowButtons buttons;
  final VoidCallback onRestore;
  final VoidCallback onForget;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final when = DateTime.fromMillisecondsSinceEpoch(item.binnedAt * 1000);
    final words = MaterialLocalizations.of(context);
    final date = words.formatMediumDate(when);
    final gone = words.formatMediumDate(DateTime(when.year, when.month, when.day + 30));
    final inside = switch (item.subPages) {
      0 => '',
      1 => ', with its sub-page',
      final count => ', with its $count sub-pages',
    };
    return Container(
      padding: const EdgeInsets.symmetric(vertical: Space.md),
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: palette.border)),
      ),
      // The buttons go under the words where they don't fit beside them.
      child: Wrap(
        alignment: WrapAlignment.spaceBetween,
        crossAxisAlignment: WrapCrossAlignment.center,
        spacing: Space.md,
        runSpacing: Space.sm,
        children: [
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                item.title.isEmpty ? 'Untitled' : item.title,
                style: TextStyle(fontSize: Font.body, color: palette.text),
              ),
              Text(
                'Deleted $date$inside · gone after $gone',
                style: TextStyle(fontSize: Font.small, color: palette.muted),
              ),
            ],
          ),
          Wrap(
            spacing: Space.sm,
            runSpacing: Space.sm,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              LabelButton('Restore', busy: busy, focusNode: buttons.restore, onPressed: onRestore),
              Pressable(
                label: 'Delete forever',
                focusNode: buttons.forget,
                onPressed: busy ? null : onForget,
                padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.xs),
                child: Text(
                  'Delete forever…',
                  style: TextStyle(fontSize: Font.ui, color: palette.error),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
