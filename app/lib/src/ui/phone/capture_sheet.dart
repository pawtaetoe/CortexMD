// Quick capture (React's CaptureSheet, docs/03 §5): a sheet from the bottom whose line goes
// to today's inbox page, which then opens. A failure shows in a fixed slot, the text kept.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../popup.dart';
import '../settings/settings_parts.dart';
import '../tokens.dart';

Future<void> showCaptureSheet(BuildContext context, Workspace workspace) =>
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      backgroundColor: Palette.of(context).raised,
      shape: const RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(top: Radius.circular(Space.radius + 8)),
      ),
      builder: (context) => CaptureSheet(workspace: workspace),
    );

class CaptureSheet extends StatefulWidget {
  const CaptureSheet({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<CaptureSheet> createState() => _CaptureSheetState();
}

class _CaptureSheetState extends State<CaptureSheet> {
  final _text = TextEditingController();
  var _saving = false;
  // Why the last try failed; the text typed stays.
  var _failure = '';

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    if (_saving || _text.text.trim().isEmpty) return;
    setState(() {
      _saving = true;
      _failure = '';
    });
    try {
      await widget.workspace.capture(_text.text);
      if (mounted) Navigator.of(context).pop();
    } on Object catch (error) {
      if (mounted) {
        setState(() {
          _saving = false;
          _failure = failureWords(error);
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    const heading = 'Quick capture';
    return Semantics(
      scopesRoute: true,
      namesRoute: true,
      explicitChildNodes: true,
      label: heading,
      child: SafeArea(
        child: Padding(
          padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
          child: Padding(
            padding: const EdgeInsets.all(Space.xl),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                PanelHeading(heading, onClose: () => Navigator.of(context).pop()),
                const SizedBox(height: Space.xs),
                Text(
                  'Adds a line to today’s inbox page.',
                  style: TextStyle(fontSize: Font.small, height: 1.5, color: palette.muted),
                ),
                const SizedBox(height: Space.lg),
                SettingsField(
                  controller: _text,
                  label: 'What to capture',
                  hint: 'An idea, a task, a link…',
                  autofocus: true,
                  onSubmitted: (_) => _save(),
                ),
                // A fixed slot, so the buttons never move when a failure shows.
                SizedBox(
                  height: 48,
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
                Row(
                  mainAxisAlignment: MainAxisAlignment.end,
                  children: [
                    LabelButton('Cancel', onPressed: () => Navigator.of(context).pop()),
                    const SizedBox(width: Space.sm),
                    // Off until something is typed; only it listens to the typing.
                    ValueListenableBuilder<TextEditingValue>(
                      valueListenable: _text,
                      builder: (context, value, _) => SaveCaptureButton(
                        saving: _saving,
                        onPressed: value.text.trim().isEmpty ? null : _save,
                      ),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

// Save, or Saving… while it goes in; public so render-scope tests can count its builds.
class SaveCaptureButton extends StatelessWidget {
  const SaveCaptureButton({super.key, required this.saving, required this.onPressed});

  final bool saving;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) => LabelButton(
    saving ? 'Saving…' : 'Save',
    tone: ButtonTone.primary,
    busy: saving,
    onPressed: onPressed,
  );
}
