// Settings → Spelling: Check spelling on or off, and the dictionary's language (the
// system's unless chosen). A phone's own spell checker follows its keyboard, so a phone
// shows the switch only.
import 'package:flutter/material.dart';

import '../../rust/api/spell.dart';
import '../../state/spelling.dart';
import '../pressable.dart';
import '../tokens.dart';
import 'settings_parts.dart';

class SpellingSection extends StatelessWidget {
  const SpellingSection({super.key, required this.spelling});

  final Spelling spelling;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return SettingsSection(
      title: 'Spelling',
      children: [
        ValueListenableBuilder<bool>(
          valueListenable: spelling.enabled,
          builder: (context, on, _) => SettingsRow(
            label: 'Check spelling',
            detail: 'Underlines misspelled words as you write. Right-click one for suggestions.',
            child: Switch(
              value: on,
              onChanged: spelling.setEnabled,
              activeTrackColor: palette.accentFill,
            ),
          ),
        ),
        ListenableBuilder(
          listenable: Listenable.merge([spelling.enabled, spelling.language, spelling.languages]),
          builder: (context, _) {
            final languages = spelling.languages.value;
            if (languages == null) return const SizedBox.shrink();
            return SettingsRow(
              label: 'Language',
              detail: 'Add Hunspell dictionaries (.aff and .dic) to the app’s dictionaries folder.',
              child: _LanguagePicker(
                languages: languages,
                chosen: spelling.language.value,
                enabled: spelling.enabled.value,
                onChosen: spelling.setLanguage,
              ),
            );
          },
        ),
        ValueListenableBuilder<String?>(
          valueListenable: spelling.problem,
          builder: (context, problem, _) =>
              problem == null ? const SizedBox.shrink() : FailureLine(problem),
        ),
      ],
    );
  }
}

// `en_US` as `en-US`, as language tags are written.
String _tag(String language) => language.replaceAll('_', '-');

class _LanguagePicker extends StatelessWidget {
  const _LanguagePicker({
    required this.languages,
    required this.chosen,
    required this.enabled,
    required this.onChosen,
  });

  final SpellLanguages languages;
  // Null follows the system's language.
  final String? chosen;
  final bool enabled;
  final ValueChanged<String?> onChosen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final current = chosen == null ? 'System (${_tag(languages.system)})' : _tag(chosen!);
    Widget item(String? language, String name) => MenuItemButton(
      onPressed: () => onChosen(language),
      trailingIcon: language == chosen ? Icon(Icons.check, size: 16, color: palette.muted) : null,
      child: Text(name, style: const TextStyle(fontSize: Font.ui)),
    );
    return MenuAnchor(
      menuChildren: [
        item(null, 'System (${_tag(languages.system)})'),
        for (final language in languages.available) item(language, _tag(language)),
      ],
      builder: (context, menu, _) => Pressable(
        onPressed: enabled ? () => menu.isOpen ? menu.close() : menu.open() : null,
        label: 'Language: $current',
        padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.xs),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              current,
              style: TextStyle(fontSize: Font.ui, color: enabled ? palette.text : palette.faint),
            ),
            const SizedBox(width: Space.xs),
            Icon(Icons.expand_more, size: 16, color: palette.muted),
          ],
        ),
      ),
    );
  }
}
