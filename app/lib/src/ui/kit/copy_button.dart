// A button that copies one text, saying so in its own words for two seconds and to screen
// readers. A copy leaves nothing else to see.
import 'dart:async';

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'buttons.dart';

const _saysCopied = Duration(seconds: 2);

class CopyButton extends StatefulWidget {
  const CopyButton(this.label, {super.key, required this.text, required this.announced});

  final String label;
  final String text;
  // What screen readers are told once it is copied.
  final String announced;

  @override
  State<CopyButton> createState() => _CopyButtonState();
}

class _CopyButtonState extends State<CopyButton> {
  // What was last copied, for two seconds.
  String? _copied;
  Timer? _forget;

  @override
  void dispose() {
    _forget?.cancel();
    super.dispose();
  }

  Future<void> _copy() async {
    final text = widget.text;
    await Clipboard.setData(ClipboardData(text: text));
    if (!mounted) return;
    SemanticsService.sendAnnouncement(
      View.of(context),
      widget.announced,
      Directionality.of(context),
    );
    setState(() => _copied = text);
    _forget?.cancel();
    _forget = Timer(_saysCopied, () => setState(() => _copied = null));
  }

  @override
  Widget build(BuildContext context) => LabelButton(
    widget.label,
    tone: ButtonTone.primary,
    doneLabel: 'Copied',
    done: _copied == widget.text,
    onPressed: _copy,
  );
}
