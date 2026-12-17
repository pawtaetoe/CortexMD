// Names a page made from a template (React's TemplateDialog, docs/03 §4 item 7): a dialog, or
// a sheet from the bottom on a phone. The page lands at the top level of its template's side.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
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
  Widget dialog(BuildContext context) =>
      TemplateDialog(workspace: workspace, template: template, title: title);
  if (!isPhone(context)) return showPanel<void>(context, dialog);
  return showSheet<void>(context, dialog);
}

class TemplateDialog extends StatefulWidget {
  const TemplateDialog({
    super.key,
    required this.workspace,
    required this.template,
    required this.title,
  });

  final Workspace workspace;
  final String template;
  final String title;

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
      if (mounted) Navigator.of(context).pop();
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _busy = false;
          _failure = failureWords(error);
        });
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
          PanelHeading(heading, onClose: () => Navigator.of(context).pop()),
          const SizedBox(height: Space.xs),
          Text(
            'The page’s title, today’s date and the time fill in where the template asks.',
            style: TextStyle(fontSize: Font.small, height: 1.5, color: palette.muted),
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
          // Wraps under the failure's text when a large text size leaves no room side by side.
          Wrap(
            alignment: WrapAlignment.end,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: Space.sm,
            runSpacing: Space.sm,
            children: [
              LabelButton('Cancel', onPressed: () => Navigator.of(context).pop()),
              LabelButton(
                _busy ? 'Creating…' : 'Create page',
                tone: ButtonTone.primary,
                busy: _busy,
                onPressed: _create,
              ),
            ],
          ),
        ],
      ),
    );
    if (!isPhone(context)) return PanelCard(label: heading, child: form);
    // On a phone, a sheet over the keyboard.
    return Semantics(
      scopesRoute: true,
      namesRoute: true,
      explicitChildNodes: true,
      label: heading,
      child: SafeArea(
        child: Padding(
          padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
          child: form,
        ),
      ),
    );
  }
}
