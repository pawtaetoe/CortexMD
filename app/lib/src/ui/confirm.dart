// A confirmation before what can't be undone (docs/03 §4): it names the thing and the
// action, Cancel takes the focus, and Esc or a click outside cancels. It grows from 0.98 over
// 120 ms, a fade alone under reduced motion.
import 'package:flutter/material.dart';

import 'buttons.dart';
import 'popup.dart';
import 'tokens.dart';

Future<bool> confirm(
  BuildContext context, {
  required String title,
  required String body,
  required String action,
}) async {
  final sure = await showPanel<bool>(
    context,
    (context) => _ConfirmPanel(title: title, body: body, action: action),
  );
  return sure ?? false;
}

class _ConfirmPanel extends StatelessWidget {
  const _ConfirmPanel({required this.title, required this.body, required this.action});

  final String title;
  final String body;
  final String action;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return PanelCard(
      label: title,
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              title,
              style: TextStyle(
                fontSize: Font.body + 2,
                fontWeight: FontWeight.w600,
                color: palette.text,
              ),
            ),
            const SizedBox(height: Space.sm),
            Text(
              body,
              style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
            ),
            const SizedBox(height: Space.xl),
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                _Autofocused(
                  builder: (node) => LabelButton(
                    'Cancel',
                    focusNode: node,
                    onPressed: () => Navigator.of(context).pop(false),
                  ),
                ),
                const SizedBox(width: Space.sm),
                LabelButton(
                  action,
                  tone: ButtonTone.destructive,
                  onPressed: () => Navigator.of(context).pop(true),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

// Gives its button the focus when shown.
class _Autofocused extends StatefulWidget {
  const _Autofocused({required this.builder});

  final Widget Function(FocusNode node) builder;

  @override
  State<_Autofocused> createState() => _AutofocusedState();
}

class _AutofocusedState extends State<_Autofocused> {
  final _node = FocusNode();

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _node.requestFocus();
    });
  }

  @override
  void dispose() {
    _node.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.builder(_node);
}
