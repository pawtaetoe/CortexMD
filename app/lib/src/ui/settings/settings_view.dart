// Settings (docs/03 §4 item 11): Appearance, then the Server and, once paired, the account,
// its devices and people, then Peers, Spelling, Import, Advanced (folded: GitHub and agent
// tokens) and About.
import 'package:flutter/material.dart';

import '../../state/appearance.dart';
import '../../state/workspace.dart';
import '../buttons.dart';
import '../choice_strip.dart';
import '../tokens.dart';
import '../views/simple_views.dart';
import 'advanced_settings.dart';
import 'peers_settings.dart';
import 'server_settings.dart';
import 'settings_parts.dart';
import 'spelling_settings.dart';

class SettingsView extends StatelessWidget {
  const SettingsView({super.key, required this.workspace});

  final Workspace workspace;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final appearance = workspace.appearance;
    return ViewColumn(
      title: 'Settings',
      children: [
        SettingsSection(
          title: 'Appearance',
          children: [
            ValueListenableBuilder<ThemeChoice>(
              valueListenable: appearance.theme,
              builder: (context, theme, _) => SettingsRow(
                label: 'Theme',
                detail: 'System follows your computer’s light or dark setting.',
                child: ChoiceStrip<ThemeChoice>(
                  label: 'Theme',
                  values: ThemeChoice.values,
                  nameOf: (choice) => switch (choice) {
                    ThemeChoice.system => 'System',
                    ThemeChoice.light => 'Light',
                    ThemeChoice.dark => 'Dark',
                  },
                  chosen: theme,
                  onChosen: appearance.setTheme,
                ),
              ),
            ),
            ValueListenableBuilder<NoteFont>(
              valueListenable: appearance.font,
              builder: (context, font, _) => SettingsRow(
                label: 'Page font',
                detail: 'The font your pages are read and written in.',
                child: ChoiceStrip<NoteFont>(
                  label: 'Page font',
                  values: NoteFont.values,
                  nameOf: (choice) => switch (choice) {
                    NoteFont.sans => 'Sans',
                    NoteFont.serif => 'Serif',
                    NoteFont.mono => 'Mono',
                  },
                  chosen: font,
                  onChosen: appearance.setFont,
                ),
              ),
            ),
          ],
        ),
        ServerSettings(workspace: workspace),
        PeersSection(workspace: workspace),
        SpellingSection(spelling: workspace.spelling),
        if (notionImportOffered)
          SettingsSection(
            title: 'Import',
            children: [
              ValueListenableBuilder<(int, int)?>(
                valueListenable: workspace.notionProgress,
                builder: (context, progress, _) => SettingsRow(
                  label: 'Import from Notion',
                  detail:
                      'Choose the zip Notion exports as Markdown & CSV. Its pages land where '
                      'New page puts them; importing the same zip again picks up where it '
                      'stopped.',
                  child: LabelButton(
                    'Import from Notion…',
                    busy: progress != null,
                    onPressed: workspace.importFromNotion,
                  ),
                ),
              ),
            ],
          ),
        AdvancedSettings(workspace: workspace),
        SettingsSection(
          title: 'About',
          children: [
            Text(
              'CortexMD ${workspace.backend.appVersion}',
              style: TextStyle(fontSize: Font.ui, color: palette.text),
            ),
            const SizedBox(height: Space.xs),
            Text(
              'Your pages are Markdown files in your vault folder, readable by any editor '
              'and by AI agents.',
              style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
            ),
          ],
        ),
      ],
    );
  }
}
