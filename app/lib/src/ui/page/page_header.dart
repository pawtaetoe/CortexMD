part of 'note_view.dart';

class _Header extends StatelessWidget {
  const _Header({
    required this.path,
    required this.title,
    required this.renaming,
    required this.saving,
    required this.onRetry,
    required this.editable,
    required this.onTitle,
    required this.onEnter,
    required this.hovered,
    required this.art,
    required this.properties,
    required this.notices,
  });

  // The sidebar or palette title morphs into this page's.
  final String path;
  final ValueListenable<String> title;
  final ValueNotifier<String?> renaming;
  final ValueListenable<SaveState> saving;
  final VoidCallback onRetry;
  final bool editable;
  final ValueChanged<String> onTitle;
  final VoidCallback onEnter;
  // Whether the pointer is over the header, which shows the art's quiet buttons.
  final ValueNotifier<bool> hovered;
  // The cover and icon, above the title.
  final Widget art;
  final Widget properties;
  // About conflict copies and web images, under the properties.
  final Widget notices;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      onEnter: (_) => hovered.value = true,
      onExit: (_) => hovered.value = false,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          SaveLine(saving: saving, onRetry: onRetry),
          art,
          _TitleField(
            title: title,
            renaming: renaming,
            path: path,
            readOnly: !editable,
            onChanged: onTitle,
            onEnter: onEnter,
          ),
          properties,
          notices,
        ],
      ),
    );
  }
}

// The title, edited in place as the page's `title` property; the sidebar or palette title
// morphs into it. Rename puts the cursor in it with the title selected, so typing replaces it.
class _TitleField extends StatefulWidget {
  const _TitleField({
    required this.title,
    required this.renaming,
    required this.path,
    required this.readOnly,
    required this.onChanged,
    required this.onEnter,
  });

  final ValueListenable<String> title;
  final ValueNotifier<String?> renaming;
  final String path;
  final bool readOnly;
  final ValueChanged<String> onChanged;
  final VoidCallback onEnter;

  @override
  State<_TitleField> createState() => _TitleFieldState();
}

class _TitleFieldState extends State<_TitleField> {
  late final _text = TextEditingController(text: widget.title.value);
  final _focus = FocusNode(debugLabel: 'title');

  @override
  void initState() {
    super.initState();
    widget.title.addListener(_shown);
    widget.renaming.addListener(_rename);
    // Asked for before the page showed.
    WidgetsBinding.instance.addPostFrameCallback((_) => _rename());
  }

  // Another app's change shows unless the title is being typed in.
  void _shown() {
    if (!_focus.hasFocus && _text.text != widget.title.value) _text.text = widget.title.value;
  }

  void _rename() {
    if (!mounted || widget.readOnly || widget.renaming.value != widget.path) return;
    widget.renaming.value = null;
    _focus.requestFocus();
    _text.selection = TextSelection(baseOffset: 0, extentOffset: _text.text.length);
  }

  @override
  void dispose() {
    widget.renaming.removeListener(_rename);
    widget.title.removeListener(_shown);
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final style = Font.titleStyle(palette.text);
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.md),
      child: Semantics(
        header: true,
        child: MorphTarget(
          path: widget.path,
          text: _text.text.isEmpty ? 'Untitled' : _text.text,
          style: style,
          child: TextField(
            controller: _text,
            focusNode: _focus,
            readOnly: widget.readOnly,
            style: style,
            maxLines: null,
            inputFormatters: const [_OneLine()],
            cursorColor: palette.text,
            textInputAction: TextInputAction.next,
            onChanged: widget.onChanged,
            onSubmitted: (_) => widget.onEnter(),
            decoration: InputDecoration.collapsed(
              hintText: 'Untitled',
              hintStyle: style.copyWith(color: palette.faint),
            ),
          ),
        ),
      ),
    );
  }
}

// A title is one line: a pasted line break becomes a space, or nothing at either end.
class _OneLine extends TextInputFormatter {
  const _OneLine();

  // Whitespace runs that hold a line break.
  static final _breaks = RegExp(r'[ \t]*[\r\n][\r\n \t]*');

  @override
  TextEditingValue formatEditUpdate(TextEditingValue oldValue, TextEditingValue newValue) {
    final text = newValue.text;
    if (!text.contains(RegExp(r'[\r\n]'))) return newValue;
    final out = StringBuffer();
    // Where each offset of the pasted text lands, for the caret.
    final moved = List<int>.filled(text.length + 1, 0);
    var at = 0;
    void keep(int end) {
      for (; at < end; at++) {
        moved[at] = out.length;
        out.write(text[at]);
      }
    }

    for (final match in _breaks.allMatches(text)) {
      keep(match.start);
      moved[at] = out.length;
      if (match.start > 0 && match.end < text.length) out.write(' ');
      // A caret inside the run goes after its space.
      for (at++; at < match.end; at++) {
        moved[at] = out.length;
      }
    }
    keep(text.length);
    moved[text.length] = out.length;
    int place(int offset) => offset < 0 ? offset : moved[offset];

    final selection = newValue.selection;
    return TextEditingValue(
      text: out.toString(),
      selection: selection.copyWith(
        baseOffset: place(selection.baseOffset),
        extentOffset: place(selection.extentOffset),
      ),
    );
  }
}

// What the last save did, in a quiet line above the title; read out when it goes wrong. A
// failed save offers Retry, which saves at once. Public so tests can count its rebuilds.
class SaveLine extends StatelessWidget {
  const SaveLine({super.key, required this.saving, required this.onRetry});

  final ValueListenable<SaveState> saving;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    // At least a line tall at the reader's text size; a failed save's Retry is a finger's size
    // on touch, and the line grows to it.
    return ConstrainedBox(
      constraints: BoxConstraints(minHeight: MediaQuery.textScalerOf(context).scale(20)),
      child: ValueListenableBuilder<SaveState>(
        valueListenable: saving,
        builder: (context, state, _) {
          final (words, problem) = switch (state) {
            SaveIdle() => ('', false),
            SaveRunning() => ('Saving…', false),
            SaveDone(merged: false) => ('Saved', false),
            SaveDone(merged: true) => ('Saved, with changes made elsewhere', false),
            // The notice under the properties says these, with what to do.
            SaveConflict() || SaveDeleted() => ('', false),
            SaveFailed(:final words) => ('Couldn’t save. $words', true),
          };
          final line = Semantics(
            liveRegion: problem,
            child: Text(
              words,
              // Left, clear of the History button at the page's top right.
              textAlign: TextAlign.left,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: Font.small,
                color: problem ? palette.error : palette.faint,
              ),
            ),
          );
          if (state is! SaveFailed) return line;
          return Row(
            children: [
              Flexible(child: line),
              const SizedBox(width: Space.xs),
              Pressable(
                onPressed: onRetry,
                padding: const EdgeInsets.symmetric(horizontal: Space.xs),
                child: Text(
                  'Retry',
                  style: TextStyle(
                    fontSize: Font.small,
                    fontWeight: FontWeight.w500,
                    color: palette.error,
                  ),
                ),
              ),
            ],
          );
        },
      ),
    );
  }
}
