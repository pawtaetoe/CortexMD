// Save to CortexMD (docs/03 §5): what another app shared, shown before it goes in, saved
// as a new page under a title the person can change, or added to the end of a page they
// find by name. Pictures follow the text. The sheet stays, ready to try again, if it fails.
import 'dart:async';

import 'package:flutter/material.dart';

import '../core/backend.dart' show failureWords;
import '../core/incoming_shares.dart';
import '../rust/api/app.dart';
import '../state/workspace.dart';
import 'kit/buttons.dart';
import 'layout.dart';
import 'kit/popup.dart';
import 'kit/pressable.dart';
import 'settings/settings_parts.dart';
import 'kit/tokens.dart';

// Pages offered to add the share to.
const _shownPages = 6;

final _webLink = RegExp(r'^https?://');

// The share's title without web links; a link-only share is named by its host.
String _suggestedTitle(IncomingShare share) {
  final words = share.title.split(RegExp(r'\s+')).where((word) => !_webLink.hasMatch(word));
  final text = words.join(' ').trim();
  if (text.isNotEmpty) return text;
  return Uri.tryParse(share.title.trim())?.host ?? '';
}

Future<void> showShareSheet(BuildContext context, Workspace workspace, IncomingShare share) =>
    showPanel<void>(context, (context) => ShareSheet(workspace: workspace, share: share));

// Opens the sheet for each share that arrives while the window is up.
class ShareListener extends StatefulWidget {
  const ShareListener({super.key, required this.workspace, required this.child});

  final Workspace workspace;
  final Widget child;

  @override
  State<ShareListener> createState() => _ShareListenerState();
}

class _ShareListenerState extends State<ShareListener> {
  StreamSubscription<IncomingShare>? _shares;

  @override
  void initState() {
    super.initState();
    _shares = widget.workspace.shares().listen((share) {
      if (mounted) unawaited(showShareSheet(context, widget.workspace, share));
    });
  }

  @override
  void dispose() {
    _shares?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

class ShareSheet extends StatefulWidget {
  const ShareSheet({super.key, required this.workspace, required this.share});

  final Workspace workspace;
  final IncomingShare share;

  @override
  State<ShareSheet> createState() => _ShareSheetState();
}

class _ShareSheetState extends State<ShareSheet> {
  late final _suggested = _suggestedTitle(widget.share);
  late final _title = TextEditingController(text: _suggested);
  final _find = TextEditingController();
  // Choosing a page to add to, rather than naming a new one.
  var _adding = false;
  var _busy = false;
  List<SearchHit> _pages = const [];
  // The words last searched that the search answered, and why the latest one didn't.
  String? _answered;
  String? _failure;
  Timer? _searchSoon;

  @override
  void dispose() {
    _searchSoon?.cancel();
    _title.dispose();
    _find.dispose();
    super.dispose();
  }

  void _searchLater(String query) {
    _searchSoon?.cancel();
    _searchSoon = Timer(const Duration(milliseconds: 150), () => _search(query));
  }

  Future<void> _search(String query) async {
    final trimmed = query.trim();
    var hits = const <SearchHit>[];
    String? failure;
    if (trimmed.isNotEmpty) {
      try {
        hits = await widget.workspace.backend.search(trimmed);
      } on Object catch (error) {
        failure = failureWords(error);
      }
    }
    if (!mounted || _find.text.trim() != trimmed) return;
    setState(() {
      _pages = hits;
      _failure = failure;
      _answered = failure == null ? trimmed : null;
    });
  }

  Future<void> _save({String? page}) async {
    final title = _title.text.trim().isEmpty ? _suggested : _title.text.trim();
    setState(() => _busy = true);
    final saved = await widget.workspace.takeShare(widget.share, page: page, title: title);
    if (!mounted) return;
    if (saved) {
      Navigator.of(context).pop();
    } else {
      setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return PanelCard(
      label: 'Save to CortexMD',
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelHeading('Save to CortexMD', onClose: () => Navigator.of(context).pop()),
            const SizedBox(height: Space.md),
            _Preview(share: widget.share),
            const SizedBox(height: Space.lg),
            if (_adding) ..._chooser() else ..._newPage(),
          ],
        ),
      ),
    );
  }

  List<Widget> _newPage() => [
    SettingsField(controller: _title, label: 'New page title', onSubmitted: (_) => _save()),
    const SizedBox(height: Space.xl),
    // Stacks on a phone too narrow for both side by side.
    Wrap(
      alignment: WrapAlignment.end,
      spacing: Space.sm,
      runSpacing: Space.sm,
      children: [
        LabelButton(
          'Add to a page…',
          onPressed: _busy ? null : () => setState(() => _adding = true),
        ),
        LabelButton('Save as new page', tone: ButtonTone.primary, busy: _busy, onPressed: _save),
      ],
    ),
  ];

  List<Widget> _chooser() {
    final palette = Palette.of(context);
    final query = _find.text.trim();
    return [
      Semantics(
        label: 'Find a page',
        textField: true,
        child: TextField(
          controller: _find,
          autofocus: true,
          onChanged: _searchLater,
          textInputAction: TextInputAction.search,
          style: TextStyle(fontSize: Font.body, color: palette.text),
          decoration: InputDecoration(
            hintText: 'Find a page by name',
            hintStyle: TextStyle(color: palette.faint),
            prefixIcon: Icon(Icons.search, color: palette.muted),
            isDense: true,
          ),
        ),
      ),
      const SizedBox(height: Space.sm),
      if (_failure case final failure?)
        FailureRetry(failure, onRetry: () => _search(_find.text))
      else if (query.isNotEmpty && query == _answered && _pages.isEmpty)
        Padding(
          padding: const EdgeInsets.symmetric(vertical: Space.md),
          child: Text(
            'No page is called “$query”.',
            style: TextStyle(fontSize: Font.ui, color: palette.muted),
          ),
        ),
      for (final hit in _pages.take(_shownPages))
        Pressable(
          label: 'Add to ${hit.title}',
          onPressed: _busy ? null : () => _save(page: hit.path),
          padding: EdgeInsets.symmetric(
            horizontal: Space.sm,
            vertical: isPhone(context) ? Space.snug : Space.tight,
          ),
          child: Row(
            children: [
              Icon(Icons.description_outlined, size: 18, color: palette.muted),
              const SizedBox(width: Space.sm),
              Expanded(
                child: Text(
                  hit.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: Font.body, color: palette.text),
                ),
              ),
            ],
          ),
        ),
      const SizedBox(height: Space.lg),
      Row(
        mainAxisAlignment: MainAxisAlignment.end,
        children: [
          LabelButton('Back', onPressed: _busy ? null : () => setState(() => _adding = false)),
        ],
      ),
    ];
  }
}

// The shared text's first lines, and how many pictures come with it.
class _Preview extends StatelessWidget {
  const _Preview({required this.share});

  final IncomingShare share;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final pictures = switch (share.images.length) {
      0 => null,
      1 => '1 picture',
      final count => '$count pictures',
    };
    return Container(
      padding: const EdgeInsets.all(Space.md),
      decoration: BoxDecoration(
        color: palette.page,
        borderRadius: BorderRadius.circular(Space.radius),
        border: Border.all(color: palette.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (share.text.isNotEmpty)
            Text(
              share.text,
              maxLines: 4,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: Font.ui, height: 1.4, color: palette.text),
            ),
          if (share.text.isNotEmpty && pictures != null) const SizedBox(height: Space.sm),
          if (pictures != null)
            Row(
              children: [
                Icon(Icons.image_outlined, size: 16, color: palette.muted),
                const SizedBox(width: Space.xs),
                Text(
                  pictures,
                  style: TextStyle(fontSize: Font.small, color: palette.muted),
                ),
              ],
            ),
        ],
      ),
    );
  }
}
