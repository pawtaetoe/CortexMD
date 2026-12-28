// The vault's notices above every view (React's App notices): pages whose text couldn't be
// saved, sync that needs the user, pages
// waiting for an answer before they go, pages the server doesn't take as they are, the
// fallback vault with Try again and Choose folder…, a network drive, pages renamed or left out on opening,
// and spaces this device lost access to with their kept edits. Each listens to its own
// notice only.
import 'package:flutter/material.dart';

import '../rust/api/vaults.dart';
import '../state/page_paths.dart';
import '../state/settings_part.dart';
import '../state/sync_watch.dart';
import '../state/unsaved_text.dart';
import '../state/vault_notices.dart';
import '../state/workspace.dart';
import 'held_layer.dart';
import 'kit/buttons.dart';
import 'page/conflict_notices.dart';
import 'kit/tokens.dart';

// Pages listed before "and N more"; those not saved take a whole notice each, with two buttons.
const _shown = 5;
const _shownNotSaved = 3;

String _moreNotSaved(int more) =>
    more == 1 ? 'and 1 more page that isn’t saved' : 'and $more more pages that aren’t saved';

// Room above each notice; the first keeps clear of the tabs.
const _gap = EdgeInsets.only(top: Space.md);

class VaultNoticeStack extends StatelessWidget {
  const VaultNoticeStack({super.key, required this.workspace});

  final Workspace workspace;

  @override
  Widget build(BuildContext context) {
    final notices = workspace.vaultNotices;
    return Align(
      alignment: Alignment.topCenter,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 760),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _Pad(
              // First, as what was typed is only in memory; each gone once its page saves.
              ValueListenableBuilder<List<NotSaved>>(
                valueListenable: workspace.pages.unsaved.failed,
                builder: (context, pages, _) => Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final page in pages.take(_shownNotSaved))
                      NotSavedNotice(
                        key: ValueKey(page.path),
                        page: page,
                        name: workspace.unsavedName(page.path, page.title),
                        onRetry: () => workspace.pages.unsaved.retry(page.path),
                        onOpen: workspace.openPage,
                      ),
                    if (pages.length > _shownNotSaved)
                      Padding(
                        padding: _gap,
                        child: Text(_moreNotSaved(pages.length - _shownNotSaved)),
                      ),
                  ],
                ),
              ),
            ),
            _Pad(
              // Gone once sync recovers.
              ValueListenableBuilder<SyncView?>(
                valueListenable: workspace.sync.view,
                builder: (context, view, _) => view?.look == SyncLook.attention
                    ? NoticeBox(
                        margin: _gap,
                        label: 'Sync needs you',
                        words: view?.problem ?? 'This device isn’t syncing.',
                        actions: [
                          // A round that failed: Settings has nothing to put right.
                          if (view?.fix == SettingsPart.server)
                            LabelButton('Try again', onPressed: workspace.backend.foreground)
                          else
                            LabelButton(switch (view?.fix) {
                              SettingsPart.signIn => 'Sign in again',
                              // The phone has no update row to see.
                              SettingsPart.updates when workspace.updates != null =>
                                'See the update',
                              _ => 'Open Settings',
                            }, onPressed: () => workspace.openSettings(view?.fix)),
                        ],
                      )
                    : const SizedBox.shrink(),
              ),
            ),
            _Pad(HeldNotices(workspace: workspace, margin: _gap)),
            _Pad(
              // Each gone once its page syncs.
              ValueListenableBuilder<List<UnsavedPage>>(
                valueListenable: notices.unsaved,
                builder: (context, pages, _) => Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final page in pages.take(_shown))
                      UnsavedNotice(
                        key: ValueKey(page.path),
                        page: page,
                        name: workspace.sidebar.titleOf(page.path) ?? fileNameOf(page.path),
                        onOpen: workspace.openPage,
                      ),
                    if (pages.length > _shown)
                      Padding(
                        padding: _gap,
                        child: Text('and ${pages.length - _shown} more pages that haven’t synced'),
                      ),
                  ],
                ),
              ),
            ),
            _Pad(
              ValueListenableBuilder<FallbackVault?>(
                valueListenable: notices.fallback,
                builder: (context, gone, _) => gone == null
                    ? const SizedBox.shrink()
                    : ValueListenableBuilder<FallbackRetry>(
                        valueListenable: notices.fallbackRetry,
                        builder: (context, retry, _) => FallbackNotice(
                          words: switch (retry) {
                            RetryReady() => fallbackSummary(gone, notices.name),
                            RetryOpening() => 'Opening “${gone.name}”…',
                            RetryRefused(:final words) => words,
                          },
                          retry: retry,
                          onRetry: () => notices.retryFallback(() async {
                            // A field keeps what was typed in it, in this vault, as it loses
                            // the focus a microtask later.
                            FocusManager.instance.primaryFocus?.unfocus();
                            await null;
                            await workspace.switchVault(workspace.backend.reopenVault);
                          }),
                          onChoose: workspace.chooseVaultFolder,
                          onDismiss: notices.dismissFallback,
                        ),
                      ),
              ),
            ),
            _Pad(
              ValueListenableBuilder<bool>(
                valueListenable: notices.network,
                builder: (context, shows, _) => shows
                    ? NoticeBox(
                        margin: _gap,
                        label: 'Network drive',
                        words: networkSummary(notices.name),
                        actions: [LabelButton('Dismiss', onPressed: notices.dismissNetwork)],
                      )
                    : const SizedBox.shrink(),
              ),
            ),
            _Pad(
              ValueListenableBuilder<VaultRenames?>(
                valueListenable: notices.renames,
                builder: (context, said, _) => said == null
                    ? const SizedBox.shrink()
                    : RenamedNotice(renames: said, onDismiss: notices.dismissRenames),
              ),
            ),
            _Pad(
              ValueListenableBuilder<List<RemovedSpace>>(
                valueListenable: notices.removedSpaces,
                builder: (context, removed, _) => Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final space in removed)
                      SpaceRemovedNotice(
                        key: ValueKey(space.slug),
                        space: space,
                        keptPage: _keptPage(space.slug),
                        onOpen: workspace.openPage,
                        onDismiss: () => notices.dismissSpace(space.slug),
                      ),
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  // The first page of `orphaned/<slug>/` in the Server pages, with its title, if any.
  (String, String)? _keptPage(String slug) {
    final prefix = 'server:orphaned/$slug/';
    for (final MapEntry(:key, :value) in workspace.sidebar.pageTitles.entries) {
      if (key.startsWith(prefix)) return (key, value);
    }
    return null;
  }
}

// Room around a notice only while it shows.
class _Pad extends StatelessWidget {
  const _Pad(this.child);

  final Widget child;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(horizontal: Space.xl),
    child: child,
  );
}

// Its buttons are off while Try again opens; after a failed one, focus goes back to Try again.
class FallbackNotice extends StatefulWidget {
  const FallbackNotice({
    super.key,
    required this.words,
    required this.retry,
    required this.onRetry,
    required this.onChoose,
    required this.onDismiss,
  });

  final String words;
  final FallbackRetry retry;
  final VoidCallback onRetry;
  final VoidCallback? onChoose;
  final VoidCallback onDismiss;

  @override
  State<FallbackNotice> createState() => _FallbackNoticeState();
}

class _FallbackNoticeState extends State<FallbackNotice> {
  final _retryFocus = FocusNode(debugLabel: 'Try again');

  @override
  void didUpdateWidget(FallbackNotice old) {
    super.didUpdateWidget(old);
    // A fast failure may skip the opening frame, so any new refusal counts.
    if (widget.retry is RetryRefused && !identical(old.retry, widget.retry)) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _retryFocus.requestFocus();
      });
    }
  }

  @override
  void dispose() {
    _retryFocus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final busy = widget.retry is RetryOpening;
    final choose = widget.onChoose;
    return NoticeBox(
      margin: _gap,
      words: widget.words,
      actions: [
        LabelButton('Try again', onPressed: widget.onRetry, busy: busy, focusNode: _retryFocus),
        if (choose != null) LabelButton('Choose folder…', onPressed: choose, busy: busy),
        LabelButton('Dismiss', onPressed: widget.onDismiss, busy: busy),
      ],
    );
  }
}

// What opening the vault renamed and left out, the first few of each listed.
class RenamedNotice extends StatelessWidget {
  const RenamedNotice({super.key, required this.renames, required this.onDismiss});

  final VaultRenames renames;
  final VoidCallback onDismiss;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final renamed = renames.renamed;
    final leftOut = [
      for (final path in renames.tooLong) (path, null),
      for (final kept in renames.kept) (kept.path, keptReason(kept.reason)),
    ];
    final label = leftOut.isEmpty
        ? 'Renamed pages'
        : renamed.isNotEmpty
        ? 'Renamed and left-out pages'
        : 'Pages left out';
    final small = TextStyle(fontSize: Font.small, height: 1.5, color: palette.text);
    return NoticeBox(
      margin: _gap,
      quiet: true,
      label: label,
      words: renamedSummary(renames),
      below: Padding(
        padding: const EdgeInsets.only(top: Space.xs),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            ..._rows(renamed, small, (page) {
              return Text.rich(
                TextSpan(
                  children: [
                    TextSpan(text: '${_bare(page.from)} → '),
                    TextSpan(
                      text: _bare(page.to),
                      style: const TextStyle(fontWeight: FontWeight.w600),
                    ),
                  ],
                ),
                style: small,
                semanticsLabel: '${_bare(page.from)} is now ${_bare(page.to)}',
              );
            }),
            ..._rows(leftOut, small, (page) {
              final (path, reason) = page;
              return Text.rich(
                TextSpan(
                  children: [
                    TextSpan(text: _bare(path)),
                    if (reason != null)
                      TextSpan(
                        text: ': $reason',
                        style: TextStyle(color: palette.muted),
                      ),
                  ],
                ),
                style: small,
              );
            }),
          ],
        ),
      ),
      actions: [LabelButton('Dismiss', onPressed: onDismiss)],
    );
  }

  static String _bare(String path) => path.replaceFirst(RegExp(r'\.md$'), '');

  static List<Widget> _rows<T>(List<T> items, TextStyle style, Widget Function(T) row) => [
    for (final item in items.take(_shown)) row(item),
    if (items.length > _shown) Text('and ${items.length - _shown} more', style: style),
  ];
}

// A page whose text couldn't be saved, and why. Try again is off while its save runs, and has
// the focus back after one that failed too; Open the page shows once the page was left.
class NotSavedNotice extends StatefulWidget {
  const NotSavedNotice({
    super.key,
    required this.page,
    required this.name,
    required this.onRetry,
    required this.onOpen,
  });

  final NotSaved page;
  final String name;
  final Future<void> Function() onRetry;
  final void Function(String path, String title) onOpen;

  @override
  State<NotSavedNotice> createState() => _NotSavedNoticeState();
}

class _NotSavedNoticeState extends State<NotSavedNotice> {
  final _retryFocus = FocusNode(debugLabel: 'Try again');
  var _trying = false;

  Future<void> _retry() async {
    setState(() => _trying = true);
    await widget.onRetry();
    if (!mounted) return;
    setState(() => _trying = false);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _retryFocus.requestFocus();
    });
  }

  @override
  void dispose() {
    _retryFocus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => NoticeBox(
    margin: _gap,
    label: 'Page not saved',
    words:
        'Couldn’t save “${widget.name}”. ${widget.page.words} What you typed is kept while '
        'CortexMD stays open.',
    actions: [
      LabelButton('Try again', onPressed: _retry, busy: _trying, focusNode: _retryFocus),
      if (!widget.page.open)
        LabelButton('Open the page', onPressed: () => widget.onOpen(widget.page.path, widget.name)),
    ],
  );
}

// A page the server doesn't take as it is, and why.
class UnsavedNotice extends StatelessWidget {
  const UnsavedNotice({super.key, required this.page, required this.name, required this.onOpen});

  final UnsavedPage page;
  final String name;
  final void Function(String path, String title) onOpen;

  @override
  Widget build(BuildContext context) => NoticeBox(
    margin: _gap,
    label: 'Page not synced',
    words: unsavedSummary(page, name),
    actions: [LabelButton('Open the page', onPressed: () => onOpen(page.path, name))],
  );
}

// A space this device no longer has: the unsynced edits kept, and Open for them when they
// are among the Server pages.
class SpaceRemovedNotice extends StatelessWidget {
  const SpaceRemovedNotice({
    super.key,
    required this.space,
    required this.keptPage,
    required this.onOpen,
    required this.onDismiss,
  });

  final RemovedSpace space;
  final (String, String)? keptPage;
  final void Function(String path, String title) onOpen;
  final VoidCallback onDismiss;

  @override
  Widget build(BuildContext context) {
    final kept = space.kept > 0;
    final page = keptPage;
    final where = page == null ? 'on this computer' : 'in your Synced pages';
    return NoticeBox(
      margin: _gap,
      label: 'No access to ${space.name}',
      words: [
        'You no longer have access to “${space.name}”.',
        if (kept) 'Your edits that didn’t sync are kept in a separate copy, $where.',
      ].join(' '),
      actions: [
        if (kept && page != null)
          LabelButton('Open the kept copy', onPressed: () => onOpen(page.$1, page.$2)),
        LabelButton('Dismiss', onPressed: onDismiss),
      ],
    );
  }
}
