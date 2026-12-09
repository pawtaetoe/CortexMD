// The menu a right-click or long press on a misspelled word opens: its suggestions, then
// Add to dictionary and Ignore, then Cut, Copy and Paste. The actions are there at once;
// suggestions fill in above them as the checker finds them.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../editor_controller.dart';
import '../inline_menu.dart';
import 'floating_menu.dart';

// The platform's way of writing the shortcut with `key`.
String _shortcut(String key) =>
    defaultTargetPlatform == TargetPlatform.macOS ? '⌘$key' : 'Ctrl+$key';

class SpellMenu extends StatefulWidget {
  const SpellMenu({super.key, required this.editor, required this.panel});

  final EditorController editor;
  final SpellPanel panel;

  @override
  State<SpellMenu> createState() => _SpellMenuState();
}

class _SpellMenuState extends State<SpellMenu> {
  late final Future<List<String>> _suggestions = widget.editor.spellingSuggestions(
    widget.panel.word,
  );

  @override
  Widget build(BuildContext context) {
    final SpellMenu(:editor, :panel) = widget;
    return FutureBuilder<List<String>>(
      future: _suggestions,
      builder: (context, found) {
        final done = found.connectionState == ConnectionState.done;
        final words = found.data ?? const <String>[];
        return Semantics(
          container: true,
          label: 'Spelling of ${panel.word}',
          child: KeyboardMenu(
            heading: !done ? 'Finding suggestions…' : (words.isEmpty ? 'No suggestions' : null),
            onClose: editor.closePanel,
            entries: [
              for (final word in words)
                MenuEntry(
                  word,
                  onPick: () => editor.replaceWord(panel.lineId, panel.range, panel.word, word),
                ),
              MenuEntry(
                'Add to dictionary',
                icon: Icons.library_add_outlined,
                onPick: () => editor.addToDictionary(panel.word),
              ),
              MenuEntry(
                'Ignore',
                icon: Icons.visibility_off_outlined,
                onPick: () => editor.ignoreWord(panel.word),
              ),
              // The selection (the word, unless the click was in a wider one).
              MenuEntry('Cut', icon: Icons.content_cut, hint: _shortcut('X'), onPick: editor.cut),
              MenuEntry(
                'Copy',
                icon: Icons.content_copy_outlined,
                hint: _shortcut('C'),
                onPick: editor.copy,
              ),
              MenuEntry(
                'Paste',
                icon: Icons.content_paste,
                hint: _shortcut('V'),
                onPick: editor.paste,
              ),
            ],
          ),
        );
      },
    );
  }
}
