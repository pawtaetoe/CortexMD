// Edit a pull request's title and description (Phase D). Live: it goes straight to GitHub, so
// offline it says so in words. Only what changed is sent.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../core/github_calls.dart';
import '../../rust/api/github_pulls.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/popup.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';
import 'lock_parts.dart';

// The pull request as mirrored after the edit, or null when cancelled or nothing changed.
// `savedLate` gets it instead when the dialog was closed while saving.
Future<PullDetail?> showEditPull(
  BuildContext context,
  Workspace workspace,
  PullDetail detail, {
  required ValueChanged<PullDetail> savedLate,
}) => showPanel<PullDetail>(
  context,
  (context) => _EditPanel(workspace: workspace, detail: detail, savedLate: savedLate),
);

class _EditPanel extends StatefulWidget {
  const _EditPanel({required this.workspace, required this.detail, required this.savedLate});

  final Workspace workspace;
  final PullDetail detail;
  final ValueChanged<PullDetail> savedLate;

  @override
  State<_EditPanel> createState() => _EditPanelState();
}

class _EditPanelState extends State<_EditPanel> {
  late final _title = TextEditingController(text: widget.detail.summary.title);
  late final _body = TextEditingController(text: widget.detail.body);
  String? _failure;
  var _busy = false;

  @override
  void dispose() {
    _title.dispose();
    _body.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final title = _title.text.trim();
    if (title.isEmpty) {
      setState(() => _failure = 'Give the pull request a title.');
      return;
    }
    final (was, body) = (widget.detail, _body.text);
    final edit = PullEdit(
      title: title == was.summary.title ? null : title,
      body: body == was.body ? null : body,
    );
    if (edit.title == null && edit.body == null) {
      Navigator.of(context).pop();
      return;
    }
    setState(() {
      _busy = true;
      _failure = null;
    });
    try {
      final saved = await widget.workspace.backend.github.editPull(was.summary.pull, edit);
      if (mounted && panelOpen(context)) {
        Navigator.of(context).pop(saved);
      } else {
        widget.savedLate(saved);
      }
    } on Object catch (error) {
      if (mounted && panelOpen(context)) {
        setState(() => _failure = failureWords(error));
      } else {
        widget.workspace.notices.error('Couldn’t save the pull request. ${failureWords(error)}');
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) => PanelCard(
    label: 'Edit pull request',
    width: 520,
    child: Padding(
      padding: const EdgeInsets.all(Space.xl),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          PanelHeading('Edit pull request', onClose: () => Navigator.of(context).pop()),
          const SizedBox(height: Space.md),
          SettingsField(controller: _title, label: 'Title', autofocus: true),
          const SizedBox(height: Space.md),
          SettingsField(controller: _body, label: 'Description', minLines: 5, maxLines: 12),
          if (_failure != null) FailureLine(_failure!),
          const SizedBox(height: Space.xl),
          PanelFooter.custom(
            primary: LockedButton(
              'Save',
              workspace: widget.workspace,
              repo: issueRepo(widget.detail.summary.pull),
              tone: ButtonTone.primary,
              busy: _busy,
              onPressed: _save,
            ),
          ),
        ],
      ),
    ),
  );
}
