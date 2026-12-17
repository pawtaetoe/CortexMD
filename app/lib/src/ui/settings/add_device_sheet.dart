// Settings → Server → Devices → Add a device (docs/06 §3): a one-time link, and the server and
// code to type where a link can't be opened, that sign another of the user's devices in
// without a password. Made when the sheet opens, shown only here and never logged.
import 'package:flutter/material.dart';

import '../../core/backend.dart';
import '../../rust/api/settings.dart';
import '../kit/buttons.dart';
import '../kit/popup.dart';
import '../kit/tokens.dart';
import 'account_sections.dart';
import 'settings_parts.dart';

class AddDeviceSheet extends StatefulWidget {
  const AddDeviceSheet({super.key, required this.backend});

  final Backend backend;

  @override
  State<AddDeviceSheet> createState() => _AddDeviceSheetState();
}

class _AddDeviceSheetState extends State<AddDeviceSheet> with Loads<AddDeviceSheet, NewDeviceCode> {
  @override
  Future<NewDeviceCode> load() => widget.backend.addDevice();

  String _until(int seconds) =>
      TimeOfDay.fromDateTime(DateTime.fromMillisecondsSinceEpoch(seconds * 1000)).format(context);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final made = loaded;
    final words = TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted);
    final step = TextStyle(fontSize: Font.ui, fontWeight: FontWeight.w600, color: palette.text);
    return PanelCard(
      label: 'Add a device',
      width: 460,
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            PanelIntro(
              'Add a device',
              words: made == null
                  ? 'Sign your new device in without typing a password.'
                  : 'Sign your new device in without typing a password. The link and code '
                        'work once, until ${_until(made.expiresAt)}.',
              onClose: () => Navigator.of(context).pop(),
            ),
            const SizedBox(height: Space.lg),
            ...loadState(context),
            if (made != null) ...[
              Text('On the new device, open this link', style: step),
              const SizedBox(height: Space.sm),
              Container(
                padding: const EdgeInsets.all(Space.md),
                decoration: BoxDecoration(
                  color: palette.codeFill,
                  borderRadius: BorderRadius.circular(Space.radius),
                  border: Border.all(color: palette.border),
                ),
                child: SelectableText(
                  made.link,
                  style: TextStyle(fontSize: Font.small, height: 1.45, color: palette.text),
                ),
              ),
              const SizedBox(height: Space.sm),
              Align(
                alignment: Alignment.centerLeft,
                child: LabelButton(
                  'Copy link',
                  tone: ButtonTone.primary,
                  onPressed: () => copyAndSay(context, made.link, 'Link copied'),
                ),
              ),
              const SizedBox(height: Space.xl),
              Text('Or type the code there', style: step),
              const SizedBox(height: Space.xs),
              Text(
                'In CortexMD on the new device, open Settings → Server and choose Sign in with '
                'a code. Enter:',
                style: words,
              ),
              const SizedBox(height: Space.sm),
              SettingsLabel(
                'Server address',
                child: SelectableText(
                  made.server,
                  style: TextStyle(fontSize: Font.ui, color: palette.text),
                ),
              ),
              const SizedBox(height: Space.md),
              SettingsLabel(
                'Code',
                child: SelectableText(
                  made.code,
                  style: TextStyle(
                    fontSize: Font.heading + 4,
                    fontWeight: FontWeight.w600,
                    letterSpacing: 2,
                    color: palette.text,
                    fontFamily: Font.mono,
                    fontFamilyFallback: Font.monoFallback,
                  ),
                ),
              ),
            ],
            const SizedBox(height: Space.xl),
            Align(
              alignment: Alignment.centerRight,
              child: LabelButton('Done', onPressed: () => Navigator.of(context).pop()),
            ),
          ],
        ),
      ),
    );
  }
}
