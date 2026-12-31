// The menu a right-click or long press on a misspelled word opens: its suggestions, then
// Add to dictionary and Ignore, then Cut, Copy and Paste. The actions are there at once;
// suggestions fill in above them as the checker finds them.
import 'package:flutter/material.dart';

import '../../ui/keys.dart';
import '../../ui/kit/app_icons.dart';
import '../editor_controller.dart';
import '../inline_menu.dart';
import 'floating_menu.dart';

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
                icon: AppIcons.addToDictionary,
                onPick: () => editor.addToDictionary(panel.word),
              ),
              MenuEntry(
                'Ignore',
                icon: AppIcons.hideSecret,
                onPick: () => editor.ignoreWord(panel.word),
              ),
              // The selection (the word, unless the click was in a wider one).
              MenuEntry('Cut', icon: AppIcons.cut, hint: keyLabel('X'), onPick: editor.cut),
              MenuEntry('Copy', icon: AppIcons.copy, hint: keyLabel('C'), onPick: editor.copy),
              MenuEntry('Paste', icon: AppIcons.paste, hint: keyLabel('V'), onPick: editor.paste),
            ],
          ),
        );
      },
    );
  }
}
