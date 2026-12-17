// Settings (docs/03 §4 item 11): Appearance, then the Server and, once paired, the account,
// its devices and people, then Share with, Spelling, Import, Advanced (folded: GitHub and agent
// tokens) and About, with updates on a computer.
import 'package:flutter/material.dart';

import '../../state/appearance.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/choice_strip.dart';
import '../layout.dart';
import '../page/look_names.dart';
import '../kit/tokens.dart';
import '../views/simple_views.dart';
import 'advanced_settings.dart';
import 'peers_settings.dart';
import 'server_settings.dart';
import 'settings_parts.dart';
import 'spelling_settings.dart';
import 'update_settings.dart';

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
                detail:
                    'System follows your ${isPhone(context) ? 'device’s' : 'computer’s'} light or '
                    'dark setting.',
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
            ValueListenableBuilder<PageWidth>(
              valueListenable: appearance.width,
              builder: (context, width, _) => SettingsRow(
                label: 'Page width',
                detail: 'How wide every page is on this device.',
                child: ChoiceStrip<PageWidth>(
                  label: 'Page width',
                  values: PageWidth.values,
                  nameOf: widthName,
                  spokenOf: widthSpoken,
                  chosen: width,
                  onChosen: appearance.setWidth,
                ),
              ),
            ),
            ValueListenableBuilder<NoteFont>(
              valueListenable: appearance.font,
              builder: (context, font, _) => SettingsRow(
                label: 'Page font',
                detail:
                    'The font your pages are read and written in. A page’s ⋯ menu can '
                    'choose another for that page.',
                child: ChoiceStrip<NoteFont>(
                  label: 'Page font',
                  values: NoteFont.values,
                  nameOf: fontName,
                  chosen: font,
                  onChosen: appearance.setFont,
                ),
              ),
            ),
            ValueListenableBuilder<TextSize>(
              valueListenable: appearance.size,
              builder: (context, size, _) => SettingsRow(
                label: 'Text size',
                detail:
                    'How big the text in your pages is. A page’s ⋯ menu can choose '
                    'another for that page.',
                child: ChoiceStrip<TextSize>(
                  label: 'Text size',
                  values: TextSize.values,
                  nameOf: sizeName,
                  spokenOf: sizeSpoken,
                  chosen: size,
                  onChosen: appearance.setSize,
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
                      'Export from Notion as “Markdown & CSV”, then choose that one file. Its '
                      'pages land where New page puts them; importing the same file again picks '
                      'up where it stopped.',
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
              'Your pages are plain text files${isPhone(context) ? '' : ' in your notes folder'}, '
              'readable by any editor and by AI agents.',
              style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
            ),
            if (workspace.updates case final updates?) ...[
              const SizedBox(height: Space.sm),
              UpdateRows(updates: updates),
            ],
          ],
        ),
      ],
    );
  }
}
