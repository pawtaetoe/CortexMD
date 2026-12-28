// A confirmation before what can't be undone (docs/03 §4): it names the thing and the
// action, Cancel takes the focus, and Esc or a click outside cancels. It pops open as a panel
// does (`showPanel`). The gravest also need the name typed.
import 'package:flutter/material.dart';

import 'kit/buttons.dart';
import 'kit/popup.dart';
import 'kit/tokens.dart';

Future<bool> confirm(
  BuildContext context, {
  required String title,
  required String body,
  required String action,
  String cancel = 'Cancel',
  // Off for an action that loses nothing, whose button isn't red then.
  bool destructive = true,
  // Off over a popup that has dimmed the window already.
  bool dims = true,
}) async {
  final sure = await showPanel<bool>(
    context,
    dims: dims,
    (context) => _ConfirmPanel(
      title: title,
      body: body,
      action: action,
      cancel: cancel,
      tone: destructive ? ButtonTone.destructive : ButtonTone.primary,
    ),
  );
  return sure ?? false;
}

// As `confirm`, between two answers that both change something: true for `action`, false for
// `keep`, null when put off. Not now takes the focus, as a question sync starts can come while
// the user types. `details`, under the body, is what the question is about.
Future<bool?> choose(
  BuildContext context, {
  required String title,
  required String body,
  required Widget details,
  required String keep,
  required String action,
}) => showPanel<bool>(
  context,
  (context) => _ConfirmPanel(
    title: title,
    body: body,
    details: details,
    action: action,
    cancel: 'Not now',
    keep: keep,
  ),
);

// As `confirm`, for what can't be taken back at all (making a repository public, removing
// someone): the action stays off until `name` is typed.
Future<bool> confirmTyped(
  BuildContext context, {
  required String title,
  required String body,
  required String action,
  required String name,
}) async {
  final sure = await showPanel<bool>(
    context,
    (context) => _TypedPanel(title: title, body: body, action: action, name: name),
  );
  return sure ?? false;
}

class _TypedPanel extends StatefulWidget {
  const _TypedPanel({
    required this.title,
    required this.body,
    required this.action,
    required this.name,
  });

  final String title;
  final String body;
  final String action;
  final String name;

  @override
  State<_TypedPanel> createState() => _TypedPanelState();
}

class _TypedPanelState extends State<_TypedPanel> {
  final _typed = TextEditingController();

  @override
  void dispose() {
    _typed.dispose();
    super.dispose();
  }

  bool get _matches => _typed.text.trim() == widget.name;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return PanelCard(
      label: widget.title,
      child: Padding(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              widget.title,
              style: TextStyle(
                fontSize: Font.heading,
                fontWeight: FontWeight.w600,
                color: palette.text,
              ),
            ),
            const SizedBox(height: Space.sm),
            Text(
              widget.body,
              style: TextStyle(fontSize: Font.uiFor(context), height: 1.5, color: palette.muted),
            ),
            const SizedBox(height: Space.md),
            Text(
              'Type ${widget.name} to confirm.',
              style: TextStyle(fontSize: Font.small, color: palette.muted),
            ),
            const SizedBox(height: Space.xs),
            TextField(
              controller: _typed,
              autofocus: true,
              autocorrect: false,
              onChanged: (_) => setState(() {}),
              onSubmitted: (_) {
                if (_matches) Navigator.of(context).pop(true);
              },
              style: TextStyle(fontSize: Font.uiFor(context), color: palette.text),
              decoration: InputDecoration(
                isDense: true,
                hintText: widget.name,
                hintStyle: TextStyle(color: palette.faint),
                border: OutlineInputBorder(borderRadius: BorderRadius.circular(Space.radiusSm)),
              ),
            ),
            const SizedBox(height: Space.xl),
            PanelFooter.custom(
              primary: LabelButton(
                widget.action,
                tone: ButtonTone.destructive,
                onPressed: _matches ? () => Navigator.of(context).pop(true) : null,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _ConfirmPanel extends StatelessWidget {
  const _ConfirmPanel({
    required this.title,
    required this.body,
    required this.action,
    required this.cancel,
    this.tone = ButtonTone.destructive,
    this.keep,
    this.details,
  });

  final String title;
  final String body;
  final Widget? details;
  final String action;
  final String cancel;
  final ButtonTone tone;
  final String? keep;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return PanelCard(
      label: title,
      scrolls: false,
      // Long words or a large text size scroll on a phone too.
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(Space.xl),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              title,
              style: TextStyle(
                fontSize: Font.heading,
                fontWeight: FontWeight.w600,
                color: palette.text,
              ),
            ),
            const SizedBox(height: Space.sm),
            Text(
              body,
              style: TextStyle(fontSize: Font.uiFor(context), height: 1.5, color: palette.muted),
            ),
            if (details case final details?) ...[const SizedBox(height: Space.md), details],
            const SizedBox(height: Space.xl),
            SizedBox(
              width: double.infinity,
              child: Wrap(
                alignment: WrapAlignment.end,
                spacing: Space.sm,
                runSpacing: Space.sm,
                children: [
                  _Autofocused(
                    builder: (node) => LabelButton(
                      cancel,
                      focusNode: node,
                      onPressed: () => Navigator.of(context).pop(),
                    ),
                  ),
                  LabelButton(action, tone: tone, onPressed: () => Navigator.of(context).pop(true)),
                  if (keep case final keep?)
                    LabelButton(
                      keep,
                      tone: ButtonTone.primary,
                      onPressed: () => Navigator.of(context).pop(false),
                    ),
                ],
              ),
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
