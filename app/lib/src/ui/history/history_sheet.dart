// A page's history (docs/03 §4): a side sheet over the right of the main area listing past
// versions, newest first, each restorable. Restoring writes that text as a new version, so
// it can itself be undone from here. The sheet slides 12 px and fades in over 160 ms (a
// fade alone under reduced motion); Esc or × closes it.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../core/backend.dart';
import '../../rust/api/app.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../motion.dart';
import '../pressable.dart';
import '../tokens.dart';

const _sheet = Duration(milliseconds: 160);
const _sheetWidth = 360.0;

class HistoryLayer extends StatefulWidget {
  const HistoryLayer({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<HistoryLayer> createState() => _HistoryLayerState();
}

class _HistoryLayerState extends State<HistoryLayer> with SingleTickerProviderStateMixin {
  late final _shown = AnimationController(vsync: this, duration: _sheet);
  late final _eased = CurvedAnimation(parent: _shown, curve: Motion.curve);
  // The page shown, kept while the sheet leaves.
  String? _path;

  ValueNotifier<String?> get _history => widget.workspace.history;

  @override
  void initState() {
    super.initState();
    _history.addListener(_follow);
    widget.workspace.tabs.currentPath.addListener(_pageChanged);
  }

  @override
  void dispose() {
    _history.removeListener(_follow);
    widget.workspace.tabs.currentPath.removeListener(_pageChanged);
    _eased.dispose();
    _shown.dispose();
    super.dispose();
  }

  // Another page opening closes the sheet.
  void _pageChanged() {
    if (_history.value != null && widget.workspace.tabs.currentPath.value != _history.value) {
      _history.value = null;
    }
  }

  void _follow() {
    final path = _history.value;
    if (path != null) {
      setState(() => _path = path);
      _shown.forward();
    } else {
      _shown.reverse();
    }
  }

  @override
  Widget build(BuildContext context) {
    final reduced = Motion.reduced(context);
    return AnimatedBuilder(
      animation: _eased,
      builder: (context, child) {
        if (_shown.isDismissed || _path == null) return const SizedBox.shrink();
        return Align(
          alignment: Alignment.centerRight,
          child: Opacity(
            opacity: _eased.value,
            child: Transform.translate(
              offset: Offset(reduced ? 0 : 12 * (1 - _eased.value), 0),
              child: child,
            ),
          ),
        );
      },
      child: _path == null
          ? null
          : HistorySheet(
              key: ValueKey(_path),
              workspace: widget.workspace,
              path: _path!,
              onClose: () => _history.value = null,
            ),
    );
  }
}

class HistorySheet extends StatefulWidget {
  const HistorySheet({
    super.key,
    required this.workspace,
    required this.path,
    required this.onClose,
  });

  final Workspace workspace;
  final String path;
  final VoidCallback onClose;

  @override
  State<HistorySheet> createState() => _HistorySheetState();
}

class _HistorySheetState extends State<HistorySheet> {
  late Future<List<PageVersion>> _versions = _read();
  String? _restoring;

  Future<List<PageVersion>> _read() => widget.workspace.backend.history(widget.path);

  String _when(BuildContext context, PageVersion version) {
    final at = DateTime.fromMillisecondsSinceEpoch(version.replacedAt * 1000);
    final words = MaterialLocalizations.of(context);
    return '${words.formatMediumDate(at)}, ${words.formatTimeOfDay(TimeOfDay.fromDateTime(at))}';
  }

  Future<void> _restore(PageVersion version, String when) async {
    setState(() => _restoring = version.hash);
    final done = await widget.workspace.restoreVersion(widget.path, version, when);
    if (!mounted) return;
    setState(() {
      _restoring = null;
      if (done) _versions = _read();
    });
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final title = widget.workspace.sidebar.titleOf(widget.path) ?? 'this page';
    return CallbackShortcuts(
      bindings: {const SingleActivator(LogicalKeyboardKey.escape): widget.onClose},
      child: FocusScope(
        autofocus: true,
        child: Semantics(
          container: true,
          explicitChildNodes: true,
          label: 'History of $title',
          child: Container(
            // As wide as a phone's screen allows.
            width: double.infinity,
            constraints: const BoxConstraints(maxWidth: _sheetWidth),
            margin: const EdgeInsets.all(Space.sm),
            decoration: BoxDecoration(
              color: palette.raised,
              borderRadius: BorderRadius.circular(Space.radius + 4),
              border: Border.all(color: palette.border),
              boxShadow: const [
                BoxShadow(color: Color(0x261C1917), blurRadius: 24, offset: Offset(0, 8)),
              ],
            ),
            child: Material(
              type: MaterialType.transparency,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Padding(
                    padding: const EdgeInsets.fromLTRB(Space.lg, Space.md, Space.sm, Space.sm),
                    child: Row(
                      children: [
                        Expanded(
                          child: Semantics(
                            header: true,
                            child: Text(
                              'History',
                              style: TextStyle(
                                fontSize: Font.body,
                                fontWeight: FontWeight.w600,
                                color: palette.text,
                              ),
                            ),
                          ),
                        ),
                        Pressable(
                          onPressed: widget.onClose,
                          label: 'Close history',
                          padding: const EdgeInsets.all(4),
                          child: Icon(Icons.close, size: 16, color: palette.muted),
                        ),
                      ],
                    ),
                  ),
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: Space.lg),
                    child: Text(
                      'Earlier versions of $title. Restoring one keeps today’s text here too.',
                      style: TextStyle(fontSize: Font.small, height: 1.5, color: palette.muted),
                    ),
                  ),
                  const SizedBox(height: Space.sm),
                  Divider(height: 1, thickness: 1, color: palette.border),
                  Expanded(
                    child: FutureBuilder<List<PageVersion>>(
                      future: _versions,
                      builder: (context, snapshot) => _list(context, palette, snapshot),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _list(BuildContext context, Palette palette, AsyncSnapshot<List<PageVersion>> snapshot) {
    final words = TextStyle(fontSize: Font.ui, color: palette.muted);
    if (snapshot.hasError) {
      return Padding(
        padding: const EdgeInsets.all(Space.lg),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              'Couldn’t read the history. ${failureWords(snapshot.error!)}',
              style: words.copyWith(color: palette.error),
            ),
            const SizedBox(height: Space.sm),
            LabelButton('Try again', onPressed: () => setState(() => _versions = _read())),
          ],
        ),
      );
    }
    if (!snapshot.hasData) return const SizedBox.shrink();
    final versions = snapshot.data!;
    if (versions.isEmpty) {
      return Padding(
        padding: const EdgeInsets.all(Space.lg),
        child: Text('No earlier versions yet. They appear as you change the page.', style: words),
      );
    }
    return ListView.builder(
      padding: const EdgeInsets.symmetric(vertical: Space.sm),
      itemCount: versions.length,
      itemBuilder: (context, index) {
        final version = versions[index];
        final when = _when(context, version);
        return Padding(
          padding: const EdgeInsets.symmetric(horizontal: Space.lg, vertical: Space.sm),
          child: Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      when,
                      style: TextStyle(fontSize: Font.ui, color: palette.text),
                    ),
                    Text(
                      'Replaced by ${version.actor}',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(fontSize: Font.small, color: palette.muted),
                    ),
                  ],
                ),
              ),
              LabelButton(
                'Restore',
                busy: _restoring == version.hash,
                onPressed: _restoring == null ? () => _restore(version, when) : null,
              ),
            ],
          ),
        );
      },
    );
  }
}
