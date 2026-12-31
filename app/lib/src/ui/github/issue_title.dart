// An issue's title on its screen, renamed in place: tap it, type, then Enter or clicking away
// saves, and Escape keeps the old one. A title can't be empty.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../kit/app_icons.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';

class IssueTitle extends StatefulWidget {
  const IssueTitle({
    super.key,
    required this.title,
    required this.editable,
    required this.onSave,
    required this.onRefused,
  });

  final String title;
  // Whether the repository takes writes; if not the title can't be renamed.
  final bool editable;
  // The new title, trimmed and different from the old one.
  final ValueChanged<String> onSave;
  // Called when the field was left empty and the old title was kept.
  final VoidCallback onRefused;

  @override
  State<IssueTitle> createState() => _IssueTitleState();
}

class _IssueTitleState extends State<IssueTitle> {
  final _controller = TextEditingController();
  final _field = FocusNode(debugLabel: 'Issue title field');
  final _trigger = FocusNode(debugLabel: 'Issue title');
  var _editing = false;
  String? _problem;

  @override
  void initState() {
    super.initState();
    _field.addListener(_focusChanged);
  }

  @override
  void dispose() {
    _field.dispose();
    _trigger.dispose();
    _controller.dispose();
    super.dispose();
  }

  void _begin() {
    _controller.value = TextEditingValue(
      text: widget.title,
      selection: TextSelection(baseOffset: 0, extentOffset: widget.title.length),
    );
    setState(() => _editing = true);
    // Not `autofocus`, which a focused Rename button would defeat.
    WidgetsBinding.instance.addPostFrameCallback((_) => _field.requestFocus());
  }

  // Clicking or tabbing away saves, as Enter does.
  void _focusChanged() {
    if (_editing && !_field.hasFocus) _commit(blurred: true);
  }

  void _stop({required bool refocus}) {
    setState(() {
      _editing = false;
      _problem = null;
    });
    if (refocus) WidgetsBinding.instance.addPostFrameCallback((_) => _trigger.requestFocus());
  }

  void _commit({bool blurred = false}) {
    if (!_editing) return;
    final text = _controller.text.trim();
    if (text.isEmpty) {
      if (!blurred) {
        setState(() => _problem = 'A title can’t be empty. Type one, or press Esc to keep it.');
        return;
      }
      _stop(refocus: false);
      widget.onRefused();
      return;
    }
    _stop(refocus: !blurred);
    if (text != widget.title) widget.onSave(text);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final style = TextStyle(
      fontSize: Font.heading,
      fontWeight: FontWeight.w600,
      color: palette.text,
    );
    if (_editing) {
      return CallbackShortcuts(
        bindings: {const SingleActivator(LogicalKeyboardKey.escape): () => _stop(refocus: true)},
        child: Semantics(
          label: 'Title',
          child: TextField(
            controller: _controller,
            focusNode: _field,
            maxLines: 1,
            style: style,
            textInputAction: TextInputAction.done,
            // Not onSubmitted: Done would drop the focus first, and so save by blurring.
            onEditingComplete: _commit,
            // A click elsewhere ends the edit on a computer too.
            onTapOutside: (_) => _field.unfocus(),
            onChanged: (_) {
              if (_problem != null) setState(() => _problem = null);
            },
            decoration: InputDecoration(
              isDense: true,
              errorText: _problem,
              errorMaxLines: 2,
              // Clear of the edge and ring, which are drawn inside the field.
              contentPadding: const EdgeInsets.all(Space.sm),
            ),
          ),
        ),
      );
    }
    // A read-only repository's title is words alone, with no rename on offer.
    if (!widget.editable) {
      return Semantics(
        header: true,
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: Space.xs, horizontal: Space.xs),
          child: Text(widget.title, maxLines: 3, overflow: TextOverflow.ellipsis, style: style),
        ),
      );
    }
    return Semantics(
      header: true,
      child: Pressable(
        focusNode: _trigger,
        onPressed: _begin,
        label: 'Title: ${widget.title}. Rename',
        padding: const EdgeInsets.symmetric(vertical: Space.xs, horizontal: Space.xs),
        child: ExcludeSemantics(
          child: Row(
            children: [
              Flexible(
                child: Text(
                  widget.title,
                  maxLines: 3,
                  overflow: TextOverflow.ellipsis,
                  style: style,
                ),
              ),
              const SizedBox(width: Space.sm),
              Icon(AppIcons.edit, size: 14, color: palette.faint),
            ],
          ),
        ),
      ),
    );
  }
}
