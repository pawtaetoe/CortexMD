// Settings → Share with (docs/06 §11): the people the user works with, offered first when sharing
// a page or assigning an issue. Kept on the server once one is set up, else on this device.
// Adding or removing a person changes nobody's access. A GitHub username shows only once a
// GitHub token is set in Advanced, as issues are the only thing it helps with.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/people.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/popup.dart';
import '../kit/tokens.dart';
import 'settings_parts.dart';

class PeersSection extends StatefulWidget {
  const PeersSection({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<PeersSection> createState() => _PeersSectionState();
}

class _PeersSectionState extends State<PeersSection> with Loads<PeersSection, PeerList> {
  final _name = TextEditingController();
  final _email = TextEditingController();
  final _login = TextEditingController();
  String? _problem;
  var _busy = false;
  // Whether a GitHub token is set, read with the list; the username field shows only then.
  var _githubOn = false;

  @override
  Future<PeerList> load() async {
    _githubOn = (await widget.workspace.backend.github.settings()).token != 'none';
    return widget.workspace.backend.people.peers();
  }

  @override
  void dispose() {
    _name.dispose();
    _email.dispose();
    _login.dispose();
    super.dispose();
  }

  Future<void> _add() async {
    final name = _name.text.trim();
    final email = _email.text.trim();
    if (_personProblem(name, email) case final problem?) {
      setState(() => _problem = problem);
      return;
    }
    setState(() {
      _busy = true;
      _problem = null;
    });
    try {
      final login = _login.text.trim();
      await widget.workspace.backend.people.addPeer(
        name,
        email,
        githubLogin: login.isEmpty ? null : login,
      );
      _name.clear();
      _email.clear();
      _login.clear();
      widget.workspace.notices.say('Added $name to the people you share with.');
      await reload();
    } on Object catch (error) {
      if (mounted) setState(() => _problem = failureWords(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _edit(Peer peer) => showPanel<void>(
    context,
    (context) => _EditPeerPanel(
      workspace: widget.workspace,
      peer: peer,
      githubOn: _githubOn,
      onSaved: reload,
    ),
  );

  // Removes at once; Undo adds them back, as nobody's access hangs on this list.
  Future<void> _remove(Peer peer) async {
    final notices = widget.workspace.notices;
    try {
      await widget.workspace.backend.people.removePeer(peer.id);
      notices.say(
        'Removed ${peer.name} from the people you share with.',
        actionLabel: 'Undo',
        action: () => _putBack(peer),
      );
      await reload();
    } on Object catch (error) {
      notices.error('Couldn’t remove ${peer.name}. ${failureWords(error)}');
    }
  }

  Future<void> _putBack(Peer peer) async {
    try {
      await widget.workspace.backend.people.addPeer(
        peer.name,
        peer.email,
        githubLogin: peer.githubLogin,
      );
      await reload();
    } on Object catch (error) {
      widget.workspace.notices.error('Couldn’t put ${peer.name} back. ${failureWords(error)}');
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final list = loaded;
    return SettingsSection(
      title: 'People',
      note:
          'People you work with, offered first when you share a page'
          '${_githubOn ? ' or assign an issue' : ''}. '
          'Adding someone here changes nobody’s access.',
      children: [
        ...loadState(context),
        if (list != null) ...[
          if (list.kept != 'server')
            Padding(
              padding: const EdgeInsets.only(bottom: Space.sm),
              child: Text(
                list.kept == 'device'
                    ? 'Kept on this device, as no server is set up.'
                    : 'The server isn’t answering, so this is the list as last read.',
                style: TextStyle(fontSize: Font.small, color: palette.muted),
              ),
            ),
          if (list.peers.isEmpty)
            Text(
              'No one yet.',
              style: TextStyle(fontSize: Font.ui, color: palette.muted),
            ),
          for (final peer in list.peers)
            SettingsRow(
              label: peer.name,
              detail: [
                peer.email,
                if (_githubOn && peer.githubLogin != null) 'GitHub ${peer.githubLogin}',
              ].join(', '),
              child: Wrap(
                spacing: Space.sm,
                runSpacing: Space.sm,
                children: [
                  LabelButton('Edit…', onPressed: () => _edit(peer)),
                  LabelButton(
                    'Remove person',
                    tone: ButtonTone.destructive,
                    onPressed: () => _remove(peer),
                  ),
                ],
              ),
            ),
        ],
        AddRow(
          children: [
            Expanded(
              child: SettingsField(controller: _name, label: 'Name'),
            ),
            Expanded(
              child: SettingsField(
                controller: _email,
                label: 'Email',
                hint: 'grace@example.com',
                keyboardType: TextInputType.emailAddress,
                autofillHints: const [AutofillHints.email],
              ),
            ),
            if (_githubOn)
              Expanded(
                child: SettingsField(controller: _login, label: 'GitHub username (optional)'),
              ),
            LabelButton('Add a person', tone: ButtonTone.primary, busy: _busy, onPressed: _add),
          ],
        ),
        if (_problem != null) FailureLine(_problem!),
      ],
    );
  }
}

// Why a person can't be kept with this name and address, or null when they can.
String? _personProblem(String name, String email) =>
    name.isEmpty || !email.contains('@') ? 'Give their name and email address.' : null;

// A peer's name, email and GitHub username, an empty username clearing it. It saves them and
// closes, or stays and says why not. The username field shows only while a GitHub token is
// set; otherwise it keeps the saved one.
class _EditPeerPanel extends StatefulWidget {
  const _EditPeerPanel({
    required this.workspace,
    required this.peer,
    required this.githubOn,
    required this.onSaved,
  });

  final Workspace workspace;
  final Peer peer;
  final bool githubOn;
  final VoidCallback onSaved;

  @override
  State<_EditPeerPanel> createState() => _EditPeerPanelState();
}

class _EditPeerPanelState extends State<_EditPeerPanel> with RunsBusy<_EditPeerPanel> {
  late final _name = TextEditingController(text: widget.peer.name);
  late final _email = TextEditingController(text: widget.peer.email);
  late final _login = TextEditingController(text: widget.peer.githubLogin ?? '');

  @override
  void dispose() {
    _name.dispose();
    _email.dispose();
    _login.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    if (busy) return;
    final name = _name.text.trim();
    final email = _email.text.trim();
    if (_personProblem(name, email) case final problem?) {
      setState(() => failure = problem);
      return;
    }
    final doing = 'save ${widget.peer.name}';
    final notices = widget.workspace.notices;
    await runBusy(() async {
      try {
        await widget.workspace.backend.people.editPeer(
          widget.peer.id,
          name: name,
          email: email,
          githubLogin: _login.text.trim(),
        );
      } on Object catch (error) {
        if (mounted && panelOpen(context)) rethrow;
        // Closed meanwhile, so there is no form left to say it.
        return notices.error('Couldn’t $doing. ${failureWords(error)}');
      }
      notices.say('Saved $name.');
      widget.onSaved();
      if (mounted && panelOpen(context)) Navigator.of(context).pop();
    }, doing: doing);
  }

  @override
  Widget build(BuildContext context) => PanelCard(
    label: 'Edit ${widget.peer.name}',
    child: Padding(
      padding: const EdgeInsets.all(Space.xl),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          PanelHeading('Edit ${widget.peer.name}', onClose: () => Navigator.of(context).pop()),
          const SizedBox(height: Space.md),
          SettingsField(controller: _name, label: 'Name', autofocus: true),
          const SizedBox(height: Space.md),
          SettingsField(
            controller: _email,
            label: 'Email',
            keyboardType: TextInputType.emailAddress,
            autofillHints: const [AutofillHints.email],
          ),
          if (widget.githubOn) ...[
            const SizedBox(height: Space.md),
            SettingsField(
              controller: _login,
              label: 'GitHub username',
              onSubmitted: (_) => _save(),
            ),
          ],
          if (failure case final failure?) FailureLine(failure),
          const SizedBox(height: Space.xl),
          Align(
            alignment: Alignment.centerRight,
            child: LabelButton('Save', tone: ButtonTone.primary, busy: busy, onPressed: _save),
          ),
        ],
      ),
    ),
  );
}
