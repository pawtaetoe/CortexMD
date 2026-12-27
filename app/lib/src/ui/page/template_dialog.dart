// Names a page made from a template (React's TemplateDialog, docs/03 §4 item 7): a dialog, or
// a sheet from the bottom on a phone. The page lands at the top level of its template's side.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../state/workspace.dart';
import '../layout.dart';
import '../kit/popup.dart';
import '../settings/settings_parts.dart';
import '../kit/tokens.dart';

Future<void> showTemplateDialog(
  BuildContext context,
  Workspace workspace,
  String template,
  String title,
) {
  // It stays the kind it opened as, whatever the window's width becomes.
  final sheet = isPhone(context);
  Widget dialog(BuildContext context) =>
      TemplateDialog(workspace: workspace, template: template, title: title, sheet: sheet);
  return sheet ? showSheet<void>(context, dialog) : showPanel<void>(context, dialog);
}

class TemplateDialog extends StatefulWidget {
  const TemplateDialog({
    super.key,
    required this.workspace,
    required this.template,
    required this.title,
    required this.sheet,
  });

  final Workspace workspace;
  final String template;
  final String title;
  final bool sheet;

  @override
  State<TemplateDialog> createState() => _TemplateDialogState();
}

class _TemplateDialogState extends State<TemplateDialog> {
  final _name = TextEditingController();
  var _busy = false;
  // Why the last try failed; the title typed stays.
  var _failure = '';

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _create() async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _failure = '';
    });
    try {
      await widget.workspace.newFromTemplate(widget.template, _name.text.trim());
      if (mounted && panelOpen(context)) Navigator.of(context).pop();
    } on Object catch (error) {
      if (mounted && panelOpen(context)) {
        setState(() {
          _busy = false;
          _failure = failureWords(error);
        });
      } else {
        widget.workspace.notices.error('Couldn’t make the page. ${failureWords(error)}');
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final heading = 'New from “${widget.title}”';
    final form = Padding(
      padding: const EdgeInsets.all(Space.xl),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          PanelIntro(
            heading,
            words: 'The page’s title, today’s date and the time fill in where the template asks.',
            onClose: () => Navigator.of(context).pop(),
          ),
          const SizedBox(height: Space.lg),
          SettingsField(
            controller: _name,
            label: 'Page title',
            hint: 'Untitled',
            autofocus: true,
            onSubmitted: (_) => _create(),
          ),
          // A slot of two lines at the reader's text size, so the buttons never move when a
          // failure shows.
          ConstrainedBox(
            constraints: BoxConstraints(
              minHeight: Space.sm + MediaQuery.textScalerOf(context).scale(40),
            ),
            child: Semantics(
              liveRegion: true,
              child: Padding(
                padding: const EdgeInsets.only(top: Space.sm),
                child: Text(
                  _failure,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: Font.small, color: palette.error),
                ),
              ),
            ),
          ),
          const SizedBox(height: Space.sm),
          PanelFooter(action: _busy ? 'Creating…' : 'Create page', onAction: _create, busy: _busy),
        ],
      ),
    );
    if (!widget.sheet) return PanelCard(label: heading, child: form);
    // Over the keyboard.
    return Semantics(
      scopesRoute: true,
      namesRoute: true,
      explicitChildNodes: true,
      label: heading,
      child: SafeArea(
        child: Padding(
          padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
          child: SingleChildScrollView(child: form),
        ),
      ),
    );
  }
}
