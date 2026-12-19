// Settings → Spelling: Check spelling on or off, and the dictionary's language (the
// system's unless chosen). A phone's own spell checker follows its keyboard, so a phone
// shows the switch only.
import 'package:flutter/material.dart';

import '../../rust/api/spell.dart';
import '../../state/spelling.dart';
import '../kit/menu_button.dart';
import '../kit/popup.dart';
import '../kit/app_switch.dart';
import 'language_names.dart';
import 'settings_parts.dart';

class SpellingSection extends StatelessWidget {
  const SpellingSection({super.key, required this.spelling});

  final Spelling spelling;

  @override
  Widget build(BuildContext context) {
    return SettingsSection(
      title: 'Spelling',
      children: [
        ValueListenableBuilder<bool>(
          valueListenable: spelling.enabled,
          builder: (context, on, _) => SettingsRow(
            label: 'Check spelling',
            detail: 'Underlines misspelled words as you write. Right-click one for suggestions.',
            child: AppSwitch(value: on, onChanged: spelling.setEnabled),
          ),
        ),
        ListenableBuilder(
          listenable: Listenable.merge([spelling.enabled, spelling.language, spelling.languages]),
          builder: (context, _) {
            final languages = spelling.languages.value;
            if (languages == null) return const SizedBox.shrink();
            return SettingsRow(
              label: 'Language',
              detail: 'Choose the language your pages are checked in.',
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
          valueListenable: spelling.listProblem,
          builder: (context, problem, _) => problem == null
              ? const SizedBox.shrink()
              : FailureRetry(problem, onRetry: spelling.listLanguages),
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
    final system = 'System (${languageName(languages.system)})';
    final current = chosen == null ? system : languageName(chosen!);
    MenuEntry item(String? language, String name) =>
        MenuEntry(name, () => onChosen(language), checked: language == chosen);
    return Semantics(
      label: 'Language',
      child: MenuButton(
        current,
        enabled: enabled,
        entries: [
          item(null, system),
          for (final language in languages.available) item(language, languageName(language)),
        ],
      ),
    );
  }
}
