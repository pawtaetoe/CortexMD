// The vault switcher (docs/03 §5; React's VaultPanel), from the vault's name at the top of
// the sidebar on desktop: the vaults opened on this device, each opening in place of this
// one, and Open another folder…, which asks before making a folder into a vault. A vault
// that can't open says why, with Remove, which takes it off the list and leaves its folder.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/vaults.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../layout.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';

// `picking` opens the folder picker at once, as the palette's Open notes folder… does.
Future<void> showVaultPanel(BuildContext context, Workspace workspace, {bool picking = false}) =>
    showPanel<void>(context, (context) => VaultPanel(workspace: workspace, picking: picking));

// What the panel is doing.
sealed class _Step {
  const _Step();
}

class _Idle extends _Step {
  const _Idle([this.note]);

  // Said under the list, as when the open folder was picked again.
  final String? note;
}

class _Checking extends _Step {
  const _Checking();
}

class _Confirm extends _Step {
  const _Confirm(this.choice);

  final FolderChoice choice;
}

class _Refused extends _Step {
  const _Refused(this.message);

  final String message;
}

class _Opening extends _Step {
  const _Opening(this.name);

  final String name;
}

class VaultPanel extends StatefulWidget {
  const VaultPanel({super.key, required this.workspace, this.picking = false});

  final Workspace workspace;
  final bool picking;

  @override
  State<VaultPanel> createState() => _VaultPanelState();
}

class _VaultPanelState extends State<VaultPanel> {
  late Future<List<KnownVault>> _vaults = widget.workspace.backend.listVaults();
  _Step _step = const _Idle();

  @override
  void initState() {
    super.initState();
    if (widget.picking) WidgetsBinding.instance.addPostFrameCallback((_) => _choose());
  }

  // Why a listed vault couldn't open, above the list.
  String? _problem;

  Backend get _backend => widget.workspace.backend;

  bool get _busy => _step is _Opening || _step is _Checking;

  void _show(_Step step) {
    if (mounted) setState(() => _step = step);
  }

  // Opens a vault with `open`; a listed one that fails goes back to the list, read again,
  // saying why; a picked one offers another pick.
  Future<void> _open(String name, Future<void> Function() open, {bool listed = false}) async {
    setState(() {
      _problem = null;
      _step = _Opening(name);
    });
    try {
      await widget.workspace.switchVault(open);
      // The window started over on the vault now open.
      if (mounted && panelOpen(context)) closePanel<void>(context);
    } on Object catch (error) {
      if (!mounted || !panelOpen(context)) {
        widget.workspace.notices.error('Couldn’t open “$name”. ${failureWords(error)}');
        return;
      }
      if (!listed) return _show(_Refused(failureWords(error)));
      setState(() {
        _problem = failureWords(error);
        _step = const _Idle();
        _vaults = _backend.listVaults();
      });
    }
  }

  Future<void> _choose() async {
    _show(const _Checking());
    final String? folder;
    final FolderChoice choice;
    try {
      folder = await widget.workspace.pickFolder();
      if (folder == null) return _show(const _Idle());
      choice = await _backend.checkVaultFolder(folder);
    } on Object catch (error) {
      return _show(_Refused(failureWords(error)));
    }
    // Closed while choosing: nothing opens.
    if (!mounted || !panelOpen(context)) return;
    switch (choice.status) {
      case 'refused':
        _show(_Refused(choice.message));
      case 'current':
        _show(_Idle('“${choice.name}” is already open.'));
      case 'confirm':
        _show(_Confirm(choice));
      default:
        await _open(choice.name, _backend.openChosenVault);
    }
  }

  Future<void> _forget(KnownVault vault) async {
    try {
      await _backend.forgetVault(vault.root);
      if (!mounted) return;
      setState(() {
        _problem = null;
        _vaults = _backend.listVaults();
      });
    } on Object catch (error) {
      if (!mounted) return;
      setState(() => _problem = 'Couldn’t remove “${vault.name}”. ${failureWords(error)}');
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final problem = _problem;
    return PanelCard(
      label: 'Notes folders',
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelIntro(
              'Notes folders',
              words:
                  'Each notes folder holds a set of pages. Switching opens another in this window.',
              onClose: _busy ? () {} : () => Navigator.of(context).pop(),
            ),
            const SizedBox(height: Space.md),
            FutureBuilder<List<KnownVault>>(
              future: _vaults,
              builder: (context, listed) => _VaultList(
                vaults: listed.data,
                failure: listed.hasError ? failureWords(listed.error!) : null,
                // Only while nothing else runs, so one switch at a time.
                onOpen: _step is _Idle
                    ? (vault) =>
                          _open(vault.name, () => _backend.openKnownVault(vault.root), listed: true)
                    : null,
                onForget: _step is _Idle ? _forget : null,
              ),
            ),
            if (problem != null) FailureLine(problem),
            const SizedBox(height: Space.md),
            _stepView(palette),
          ],
        ),
      ),
    );
  }

  Widget _stepView(Palette palette) {
    final words = TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text);
    final quiet = TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted);
    final cancel = LabelButton('Cancel', onPressed: () => _show(const _Idle()));
    return Semantics(
      liveRegion: true,
      container: true,
      child: switch (_step) {
        _Idle(:final note) => Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (note != null) ...[Text(note, style: quiet), const SizedBox(height: Space.sm)],
            LabelButton('Open another folder…', tone: ButtonTone.primary, onPressed: _choose),
          ],
        ),
        _Checking() => Text('Choose a folder in the window that opened…', style: quiet),
        _Opening(:final name) => Text('Opening “$name”…', style: quiet),
        _Refused(:final message) => Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(message, style: words.copyWith(color: palette.error)),
            const SizedBox(height: Space.md),
            Wrap(
              spacing: Space.sm,
              children: [
                LabelButton('Choose another folder…', tone: ButtonTone.primary, onPressed: _choose),
                cancel,
              ],
            ),
          ],
        ),
        _Confirm(:final choice) => Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(confirmQuestion(choice), style: words),
            if (choice.network) ...[
              const SizedBox(height: Space.sm),
              Text(
                '“${choice.name}” is on a network drive. CortexMD doesn’t support notes folders '
                'there: edits can be lost if the connection drops or another computer changes '
                'the same files. To keep them safe, move the folder to a drive in this '
                'computer.',
                style: words.copyWith(color: palette.attention),
              ),
            ],
            const SizedBox(height: Space.md),
            Wrap(
              spacing: Space.sm,
              children: [
                LabelButton(
                  choice.network ? 'Open anyway' : confirmAction(choice),
                  tone: ButtonTone.primary,
                  onPressed: () => _open(choice.name, _backend.openChosenVault),
                ),
                cancel,
              ],
            ),
          ],
        ),
      },
    );
  }
}

// What a picked folder asks before it opens, by what it holds.
String confirmQuestion(FolderChoice choice) => switch (choice.folder) {
  'vault' => 'Open the notes folder “${choice.name}”?',
  'empty' =>
    'Make a new notes folder in “${choice.name}”? CortexMD will keep your pages in it as '
        'Markdown files, with their history in a hidden .cortex folder.',
  _ =>
    'Use “${choice.name}” as your notes folder? CortexMD will show its ${choice.notes}'
        '${choice.more ? '+' : ''} Markdown '
        '${choice.notes == 1 && !choice.more ? 'file' : 'files'} as pages and keep their '
        'history in a hidden .cortex folder inside it.',
};

String confirmAction(FolderChoice choice) => switch (choice.folder) {
  'empty' => 'Make notes folder',
  'notes' => 'Use this folder',
  _ => 'Open',
};

// The listed vaults: the open one marked, one that can't open saying why with Remove.
class _VaultList extends StatelessWidget {
  const _VaultList({
    required this.vaults,
    required this.failure,
    required this.onOpen,
    required this.onForget,
  });

  final List<KnownVault>? vaults;
  final String? failure;
  final ValueChanged<KnownVault>? onOpen;
  final ValueChanged<KnownVault>? onForget;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final failure = this.failure;
    if (failure != null) {
      return Text(
        'Couldn’t list your notes folders. $failure',
        style: TextStyle(fontSize: Font.ui, color: palette.error),
      );
    }
    final vaults = this.vaults;
    // Room kept for two rows, so the panel doesn't jump when they come.
    if (vaults == null) return SizedBox(height: 2 * touchTarget);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [for (final vault in vaults) _row(context, palette, vault)],
    );
  }

  Widget _row(BuildContext context, Palette palette, KnownVault vault) {
    final unavailable = vault.unavailable;
    final open = onOpen;
    final forget = onForget;
    final detail = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          vault.name,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(
            fontSize: Font.ui,
            fontWeight: vault.open ? FontWeight.w500 : FontWeight.w400,
            color: unavailable == null ? palette.text : palette.muted,
          ),
        ),
        // Whole: folders of one name differ only here.
        Text(
          vault.root,
          style: TextStyle(fontSize: Font.small, color: palette.muted),
        ),
        if (unavailable != null)
          Text(
            unavailable,
            style: TextStyle(fontSize: Font.small, color: palette.error),
          ),
      ],
    );
    final Widget row;
    if (vault.open) {
      row = Semantics(
        label: '${vault.name}, open',
        excludeSemantics: true,
        child: Padding(
          padding: const EdgeInsets.all(Space.sm),
          child: Row(
            children: [
              Expanded(child: detail),
              Icon(AppIcons.chosen, size: 16, color: palette.accent),
            ],
          ),
        ),
      );
    } else if (unavailable != null) {
      row = Padding(
        padding: const EdgeInsets.all(Space.sm),
        child: Row(
          children: [
            Expanded(child: detail),
            LabelButton('Remove', onPressed: forget == null ? null : () => forget(vault)),
          ],
        ),
      );
    } else {
      row = Pressable(
        onPressed: open == null ? null : () => open(vault),
        label: 'Open ${vault.name}',
        padding: const EdgeInsets.all(Space.sm),
        child: ExcludeSemantics(child: detail),
      );
    }
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.xxs),
      child: row,
    );
  }
}
