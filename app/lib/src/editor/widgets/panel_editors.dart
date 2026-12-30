// The small editors a panel holds: a code block's language, a callout's kind and title,
// an inline formula's TeX and a link.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../ui/kit/app_icons.dart';
import '../../ui/kit/buttons.dart';
import '../../ui/kit/kit_icon.dart';
import '../../ui/kit/pressable.dart';
import '../../ui/kit/tokens.dart';
import '../editor_controller.dart';
import '../model/blocks.dart';
import '../model/line.dart';
import 'floating_menu.dart';
import 'math_error.dart';
import 'math_view.dart';

// lowlight's `common` languages, as the React editor highlights.
const codeLanguages = [
  'arduino',
  'bash',
  'c',
  'cpp',
  'csharp',
  'css',
  'diff',
  'go',
  'graphql',
  'ini',
  'java',
  'javascript',
  'json',
  'kotlin',
  'less',
  'lua',
  'makefile',
  'markdown',
  'objectivec',
  'perl',
  'php',
  'plaintext',
  'python',
  'r',
  'ruby',
  'rust',
  'scss',
  'shell',
  'sql',
  'swift',
  'typescript',
  'vbnet',
  'wasm',
  'xml',
  'yaml',
];

// A search field over the languages; Enter takes the first match.
class LanguagePicker extends StatefulWidget {
  const LanguagePicker({super.key, required this.editor, required this.lineId});

  final EditorController editor;
  final int lineId;

  @override
  State<LanguagePicker> createState() => _LanguagePickerState();
}

class _LanguagePickerState extends State<LanguagePicker> {
  final _query = TextEditingController();
  var _index = 0;

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  List<String> get _matches {
    final words = _query.text.trim().toLowerCase();
    return [
      if (words.isEmpty) 'none',
      for (final language in codeLanguages)
        if (language.contains(words)) language,
    ];
  }

  void _pick(String language) {
    widget.editor
      ..closePanel()
      ..setLanguage(widget.lineId, language == 'none' ? null : language);
  }

  @override
  Widget build(BuildContext context) {
    final matches = _matches;
    final current = widget.editor.document.byId(widget.lineId)?.attrs?['language'] as String?;
    return MenuCard(
      width: 220,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _PanelField(
            controller: _query,
            hint: 'Search languages',
            label: 'Code language',
            onChanged: (_) => setState(() => _index = 0),
            onSubmitted: () {
              if (matches.isNotEmpty) _pick(matches[_index.clamp(0, matches.length - 1)]);
            },
            onArrow: (step) {
              if (matches.isNotEmpty) setState(() => _index = (_index + step) % matches.length);
            },
            onClose: widget.editor.closePanel,
          ),
          Flexible(
            child: MenuList(
              entries: [
                for (final language in matches)
                  MenuEntry(
                    language == 'none' ? 'No language' : language,
                    checked: language == (current ?? 'none'),
                  ),
              ],
              index: _index,
              onHighlight: (at) => setState(() => _index = at),
              onPick: (at) => _pick(matches[at]),
            ),
          ),
        ],
      ),
    );
  }
}

// A one-line field in a panel: Enter submits, Esc closes, arrows move a list below it. It takes
// the focus from the line the panel was opened on, which `autofocus` doesn't.
class _PanelField extends StatefulWidget {
  const _PanelField({
    required this.controller,
    required this.hint,
    required this.label,
    required this.onSubmitted,
    required this.onClose,
    this.onChanged,
    this.onArrow,
    this.mono = false,
  });

  final TextEditingController controller;
  final String hint;
  final String label;
  final VoidCallback onSubmitted;
  final VoidCallback onClose;
  final ValueChanged<String>? onChanged;
  final ValueChanged<int>? onArrow;
  final bool mono;

  @override
  State<_PanelField> createState() => _PanelFieldState();
}

class _PanelFieldState extends State<_PanelField> {
  final _focus = FocusNode();

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    final onArrow = widget.onArrow;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.escape:
        widget.onClose();
      case LogicalKeyboardKey.arrowDown when onArrow != null:
        onArrow(1);
      case LogicalKeyboardKey.arrowUp when onArrow != null:
        onArrow(-1);
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final mono = widget.mono;
    return Focus(
      onKeyEvent: _key,
      skipTraversal: true,
      child: Padding(
        padding: const EdgeInsets.all(Space.xs),
        child: TextField(
          controller: widget.controller,
          focusNode: _focus,
          onChanged: widget.onChanged,
          // In place of the field's own handling, which would drop the focus.
          onEditingComplete: widget.onSubmitted,
          style: TextStyle(
            fontSize: Font.ui,
            color: palette.text,
            fontFamily: mono ? Font.mono : null,
            fontFamilyFallback: mono ? Font.monoFallback : null,
          ),
          cursorColor: palette.text,
          decoration: InputDecoration(
            isDense: true,
            hintText: widget.hint,
            labelText: null,
            semanticCounterText: widget.label,
            hintStyle: TextStyle(fontSize: Font.ui, color: palette.faint),
            contentPadding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.sm),
            filled: true,
            fillColor: palette.codeFill,
            border: OutlineInputBorder(
              borderRadius: BorderRadius.circular(Space.radius),
              borderSide: BorderSide.none,
            ),
          ),
        ),
      ),
    );
  }
}

// A callout's kind and title.
class CalloutEditor extends StatefulWidget {
  const CalloutEditor({super.key, required this.editor, required this.frame});

  final EditorController editor;
  final Frame frame;

  @override
  State<CalloutEditor> createState() => _CalloutEditorState();
}

class _CalloutEditorState extends State<CalloutEditor> {
  late final _title = TextEditingController(text: widget.frame.attrs?['title'] as String? ?? '');
  late var _frame = widget.frame;

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  String get _kind => (_frame.attrs?['kind'] as String? ?? 'INFO').toUpperCase();

  void _set({String? kind, String? title}) {
    final attrs = {'kind': kind ?? _kind, 'title': title ?? _title.text};
    // The callout's lines hold a new frame with these attributes from now on.
    setState(() => _frame = widget.editor.setFrameAttrs(_frame, attrs) ?? _frame);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return MenuCard(
      width: 260,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _PanelField(
            controller: _title,
            hint: 'Title',
            label: 'Callout title',
            onChanged: (title) => _set(title: title),
            onSubmitted: widget.editor.closePanel,
            onClose: widget.editor.closePanel,
          ),
          for (final kind in calloutKinds)
            Pressable(
              onPressed: () => _set(kind: kind),
              selected: kind == _kind,
              label: _named(kind),
              padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.tight),
              child: ExcludeSemantics(
                child: Row(
                  children: [
                    KitIcon(AppIcons.colourDot, size: 10, color: palette.callout(kind)),
                    const SizedBox(width: Space.sm),
                    Expanded(
                      child: Text(
                        _named(kind),
                        style: TextStyle(fontSize: Font.ui, color: palette.text),
                      ),
                    ),
                    if (kind == _kind) Icon(AppIcons.chosen, size: 15, color: palette.accent),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }

  static String _named(String kind) => kind[0] + kind.substring(1).toLowerCase();
}

// The TeX of an inline formula, previewed as it is typed.
class MathEditor extends StatefulWidget {
  const MathEditor({super.key, required this.editor, required this.lineId, required this.offset});

  final EditorController editor;
  final int lineId;
  final int offset;

  @override
  State<MathEditor> createState() => _MathEditorState();
}

class _MathEditorState extends State<MathEditor> {
  late final _tex = TextEditingController(text: _current);

  String get _current {
    final line = widget.editor.document.byId(widget.lineId);
    final atom = line?.inline.atoms[widget.offset]?.atom;
    return ((atom?['attrs'] as Map?)?['latex'] as String?) ?? '';
  }

  @override
  void dispose() {
    _tex.dispose();
    super.dispose();
  }

  void _done() {
    final tex = _tex.text;
    widget.editor.closePanel();
    if (tex.isEmpty) widget.editor.setInlineMath(widget.lineId, widget.offset, '');
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final result = layoutMath(widget.editor.backend, _tex.text, display: false);
    return MenuCard(
      width: 320,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _PanelField(
            controller: _tex,
            hint: 'TeX, e.g. e^{i\\pi} + 1 = 0',
            label: 'Inline math',
            mono: true,
            onChanged: (tex) {
              if (tex.isNotEmpty) widget.editor.setInlineMath(widget.lineId, widget.offset, tex);
              setState(() {});
            },
            onSubmitted: _done,
            onClose: _done,
          ),
          Padding(
            padding: const EdgeInsets.all(Space.sm),
            child: switch (result) {
              (layout: final layout?, error: _, detail: _) => Center(
                child: MathPaint(layout: layout, fontSize: Font.body, color: palette.text),
              ),
              (layout: _, error: final error, detail: final detail) => MathError(
                words: error ?? '',
                detail: detail,
              ),
            },
          ),
        ],
      ),
    );
  }
}

// The address the selected text links to, chosen whole to be typed over; Enter with nothing
// typed changes nothing, and a button takes the link off. Empty for several links.
class LinkEditor extends StatefulWidget {
  const LinkEditor({super.key, required this.editor});

  final EditorController editor;

  @override
  State<LinkEditor> createState() => _LinkEditorState();
}

class _LinkEditorState extends State<LinkEditor> {
  late final Set<String> _links = widget.editor.selectionLinks();
  late final _linked = _links.length == 1 ? _links.single : '';
  late final _url = TextEditingController(text: _linked)
    ..selection = TextSelection(baseOffset: 0, extentOffset: _linked.length);
  String? _problem;

  @override
  void dispose() {
    _url.dispose();
    super.dispose();
  }

  // The selected text is gone: another app changed it while the box was open.
  bool get _textGone => widget.editor.selection?.isCollapsed ?? true;

  void _apply() {
    final text = _url.text;
    final untouched = text == _linked && (_textGone || widget.editor.selectionHasMark('link'));
    untouched || text.trim().isEmpty ? widget.editor.closePanel() : _set(text);
  }

  // Links the text to `url`, or to nothing when empty.
  void _set(String url) {
    if (_textGone) {
      setState(
        () => _problem =
            'The text you selected has changed. Copy the link, then select the text again.',
      );
    } else if (widget.editor.setLink(url)) {
      widget.editor.closePanel();
    } else {
      setState(() => _problem = 'Links start with http://, https:// or mailto:');
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    // Tab goes from the field to the button, and Esc closes from both.
    return FocusTraversalGroup(
      child: CallbackShortcuts(
        bindings: {const SingleActivator(LogicalKeyboardKey.escape): widget.editor.closePanel},
        child: MenuCard(
          width: 320,
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _PanelField(
                  controller: _url,
                  hint: 'https://…',
                  label: 'Link',
                  onSubmitted: _apply,
                  onClose: widget.editor.closePanel,
                ),
                if (_problem != null)
                  Semantics(
                    liveRegion: true,
                    child: Padding(
                      padding: const EdgeInsets.fromLTRB(Space.sm, 0, Space.sm, Space.xs),
                      child: Text(
                        _problem!,
                        style: TextStyle(fontSize: Font.small, color: palette.error),
                      ),
                    ),
                  ),
                if (_links.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.all(Space.xs),
                    child: Align(
                      alignment: Alignment.centerLeft,
                      child: LabelButton('Remove link', onPressed: () => _set('')),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
