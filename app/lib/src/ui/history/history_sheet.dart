// A page's history (docs/03 §4): a side sheet over the right of the main area listing past
// versions, newest first; each opens into its changes and can be restored. Restoring writes that
// text as a new version, so it can itself be undone from here.
// The sheet slides 12 px and fades in over `Motion.view`
// (at once under reduced motion); Esc or × closes it. It takes the focus as it opens and gives
// it back as it closes.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../core/backend.dart';
import '../../rust/api/app.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/motion.dart';
import '../kit/pressable.dart';
import '../kit/scroll_away_header.dart';
import '../kit/skeleton.dart';
import '../kit/key_areas.dart';
import '../kit/tokens.dart';
import '../page/hands_line.dart';
import 'version_row.dart';

const _sheetWidth = 360.0;

class HistoryLayer extends StatefulWidget {
  const HistoryLayer({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<HistoryLayer> createState() => _HistoryLayerState();
}

class _HistoryLayerState extends State<HistoryLayer> with SingleTickerProviderStateMixin {
  late final _shown = AnimationController(vsync: this, duration: Motion.view);
  late final _eased = CurvedAnimation(parent: _shown, curve: Motion.curve);
  // The page shown, kept while the sheet leaves.
  String? _path;
  final _sheet = FocusScopeNode(debugLabel: 'History');
  final _close = FocusNode(debugLabel: 'Close history');
  // What had the focus as the sheet opened.
  FocusNode? _before;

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
    _close.dispose();
    _sheet.dispose();
    super.dispose();
  }

  // Another page opening closes the sheet.
  void _pageChanged() {
    if (_history.value != null && widget.workspace.tabs.currentPath.value != _history.value) {
      _history.value = null;
    }
  }

  void _follow() {
    _shown.duration = Motion.switchFor(context);
    final path = _history.value;
    if (path != null) {
      setState(() => _path = path);
      _shown.forward();
      // Once the sheet is built, and a menu that opened it has given the focus back.
      WidgetsBinding.instance.addPostFrameCallback((_) => _takeFocus());
    } else {
      _shown.reverse();
      _returnFocus();
    }
  }

  void _takeFocus() {
    if (!mounted || _history.value == null) return;
    if (!_sheet.hasFocus) _before = FocusManager.instance.primaryFocus;
    _close.requestFocus();
  }

  // Not when a click has taken the focus elsewhere since, nor to what has gone.
  void _returnFocus() {
    final before = _before;
    _before = null;
    if (!_sheet.hasFocus || before == null) return;
    if (before.context != null && before.canRequestFocus) before.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: _eased,
      builder: (context, child) {
        if (_shown.isDismissed || _path == null) return const SizedBox.shrink();
        return Align(
          alignment: Alignment.centerRight,
          child: Opacity(
            opacity: _eased.value,
            child: Transform.translate(offset: Offset(12 * (1 - _eased.value), 0), child: child),
          ),
        );
      },
      child: _path == null
          ? null
          : KeyArea(
              part: KeyPart.side,
              child: HistorySheet(
                key: ValueKey(_path),
                workspace: widget.workspace,
                path: _path!,
                focus: _sheet,
                closeFocus: _close,
                onClose: () => _history.value = null,
              ),
            ),
    );
  }
}

class HistorySheet extends StatefulWidget {
  const HistorySheet({
    super.key,
    required this.workspace,
    required this.path,
    required this.focus,
    required this.closeFocus,
    required this.onClose,
  });

  final Workspace workspace;
  final String path;
  final FocusScopeNode focus;
  final FocusNode closeFocus;
  final VoidCallback onClose;

  @override
  State<HistorySheet> createState() => _HistorySheetState();
}

class _HistorySheetState extends State<HistorySheet> {
  late Future<List<PageVersion>> _versions = _read();
  String? _restoring;
  String? _name;

  @override
  void initState() {
    super.initState();
    signedInName(widget.workspace.backend).then((name) {
      if (mounted) setState(() => _name = name);
    });
  }

  Future<List<PageVersion>> _read() => widget.workspace.backend.history(widget.path);

  String _when(BuildContext context, PageVersion version) {
    final at = DateTime.fromMillisecondsSinceEpoch(version.replacedAt * 1000);
    final words = MaterialLocalizations.of(context);
    return '${words.formatMediumDate(at)}, ${words.formatTimeOfDay(TimeOfDay.fromDateTime(at))}';
  }

  Future<bool> _restore(PageVersion version, String when) async {
    setState(() => _restoring = version.hash);
    final done = await widget.workspace.restoreVersion(widget.path, version, when);
    if (!mounted) return done;
    setState(() {
      _restoring = null;
      if (done) _versions = _read();
    });
    return done;
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final title = widget.workspace.sidebar.titleOf(widget.path) ?? 'this page';
    return CallbackShortcuts(
      bindings: {const SingleActivator(LogicalKeyboardKey.escape): widget.onClose},
      child: FocusScope(
        node: widget.focus,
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
              borderRadius: BorderRadius.circular(Space.radiusLg),
              border: Border.all(color: palette.border),
              boxShadow: Elevation.raised(palette),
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
                          focusNode: widget.closeFocus,
                          label: 'Close history',
                          padding: const EdgeInsets.all(Space.xs),
                          child: Icon(AppIcons.close, size: 16, color: palette.muted),
                        ),
                      ],
                    ),
                  ),
                  // Only the note scrolls away in a low window: Close stays.
                  Expanded(
                    child: ScrollAwayHeader(
                      header: Padding(
                        padding: const EdgeInsets.fromLTRB(Space.lg, 0, Space.lg, Space.sm),
                        child: Text(
                          'Earlier versions of $title. Restoring one keeps today’s text here too.',
                          style: TextStyle(fontSize: Font.small, height: 1.5, color: palette.muted),
                        ),
                      ),
                      body: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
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
    if (firstRead(snapshot)) {
      return const Padding(
        padding: EdgeInsets.symmetric(horizontal: Space.lg, vertical: Space.sm),
        child: Skeleton(label: 'Reading history'),
      );
    }
    if (snapshot.hasError) {
      return SingleChildScrollView(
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
    final versions = snapshot.data!;
    if (versions.isEmpty) {
      return SingleChildScrollView(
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
        return VersionRow(
          key: _keyOf(version),
          workspace: widget.workspace,
          path: widget.path,
          version: version,
          when: when,
          name: _name,
          restoring: _restoring == version.hash,
          onRestore: _restoring == null ? () => _restore(version, when) : null,
        );
      },
      // An open version stays open as a newer one takes its place in the list.
      findChildIndexCallback: (key) {
        final index = versions.indexWhere((version) => _keyOf(version) == key);
        return index < 0 ? null : index;
      },
    );
  }

  // The same text can be replaced more than once.
  static ValueKey<(String, int)> _keyOf(PageVersion version) =>
      ValueKey((version.hash, version.replacedAt));
}
