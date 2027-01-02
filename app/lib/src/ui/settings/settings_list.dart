// The list of Settings' pages in three groups: beside the open page where there is room, or a
// screen of its own, each row then saying what it is set to.
import 'package:flutter/material.dart';

import '../../rust/api/github.dart';
import '../../rust/api/settings.dart';
import '../../state/settings_part.dart';
import '../../state/workspace.dart';
import '../kit/app_icons.dart';
import '../kit/pressable.dart';
import '../kit/tokens.dart';
import 'language_names.dart';
import 'look_settings.dart';
import 'settings_parts.dart';

const _groups = [
  ('You', [SettingsPage.account, SettingsPage.devices, SettingsPage.people]),
  ('This app', [SettingsPage.look, SettingsPage.writing, SettingsPage.import, SettingsPage.about]),
  ('Connections', [SettingsPage.agents, SettingsPage.github]),
];

String settingsPageName(Workspace workspace, SettingsPage page) => switch (page) {
  SettingsPage.account => 'Account',
  SettingsPage.server => 'Server',
  SettingsPage.devices => 'Devices',
  SettingsPage.people => 'People',
  SettingsPage.look => 'Look',
  SettingsPage.writing => 'Writing',
  SettingsPage.import => 'Import',
  SettingsPage.about => workspace.updates == null ? 'About' : 'Updates and about',
  SettingsPage.agents => 'Agents',
  SettingsPage.localAgents => 'Agents on this computer',
  SettingsPage.agentTokens => 'Agent tokens',
  SettingsPage.github => 'GitHub',
};

IconData? _iconOf(SettingsPage page) => switch (page) {
  SettingsPage.account => AppIcons.settingsAccount,
  SettingsPage.devices => AppIcons.settingsDevices,
  SettingsPage.people => AppIcons.settingsPeople,
  SettingsPage.look => AppIcons.settingsLook,
  SettingsPage.writing => AppIcons.settingsWriting,
  SettingsPage.import => AppIcons.settingsImport,
  SettingsPage.about => AppIcons.info,
  SettingsPage.agents => AppIcons.settingsAgents,
  SettingsPage.github => AppIcons.settingsGitHub,
  _ => null,
};

class SettingsList extends StatelessWidget {
  const SettingsList({super.key, required this.workspace, required this.row, this.inset = 0});

  final Workspace workspace;
  // How far in the groups' names start, to line up with the rows' words.
  final double inset;
  final Widget Function(SettingsPage page, String name, IconData? icon) row;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      for (final (name, pages) in _groups) ...[
        Padding(
          padding: EdgeInsets.fromLTRB(inset, Space.lg, inset, Space.xs),
          child: Semantics(header: true, child: SettingsHeading(name)),
        ),
        for (final page in pages)
          if (page != SettingsPage.import || notionImportOffered)
            row(page, settingsPageName(workspace, page), _iconOf(page)),
      ],
    ],
  );
}

// A row of the list beside the page, the open one's filled.
class SettingsListRow extends StatelessWidget {
  const SettingsListRow({
    super.key,
    required this.name,
    required this.icon,
    required this.open,
    required this.onPressed,
  });

  final String name;
  final IconData? icon;
  final bool open;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final color = open ? palette.text : palette.muted;
    return Pressable(
      selected: open,
      onPressed: onPressed,
      child: Row(
        children: [
          Icon(icon, size: 18, color: color),
          const SizedBox(width: Space.sm),
          Expanded(
            child: Text(
              name,
              style: TextStyle(
                fontSize: Font.ui,
                fontWeight: open ? FontWeight.w600 : FontWeight.w400,
                color: color,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

// The list as a screen of its own. What is read for its values shows as it comes; where that
// fails, the page itself says so.
class SettingsListScreen extends StatefulWidget {
  const SettingsListScreen({super.key, required this.workspace, required this.onOpen});

  final Workspace workspace;
  final ValueChanged<SettingsPage> onOpen;

  @override
  State<SettingsListScreen> createState() => _SettingsListScreenState();
}

class _SettingsListScreenState extends State<SettingsListScreen> {
  ServerState? _server;
  GitHubSettings? _github;

  Workspace get _workspace => widget.workspace;

  @override
  void initState() {
    super.initState();
    _read(_workspace.backend.serverState(), (state) => _server = state);
    _read(_workspace.backend.github.settings(), (settings) => _github = settings);
  }

  Future<void> _read<T>(Future<T> value, void Function(T) keep) async {
    try {
      final read = await value;
      if (mounted) setState(() => keep(read));
    } on Object {
      return;
    }
  }

  String? _valueOf(SettingsPage page) {
    final spelling = _workspace.spelling;
    return switch (page) {
      SettingsPage.account => switch (_server) {
        null => null,
        ServerState(signedIn: false) => 'Not signed in',
        ServerState(:final user) => user,
      },
      SettingsPage.look => themeName(_workspace.appearance.theme.value),
      SettingsPage.writing when !spelling.enabled.value => 'Spelling off',
      SettingsPage.writing => switch (spelling.language.value) {
        null => null,
        final language => languageName(language),
      },
      SettingsPage.github => switch (_github?.token) {
        null => null,
        'none' => 'Off',
        _ => 'On',
      },
      _ => null,
    };
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      _workspace.appearance.theme,
      _workspace.spelling.enabled,
      _workspace.spelling.language,
    ]),
    builder: (context, _) => SettingsList(
      workspace: _workspace,
      row: (page, name, icon) => SettingsLink(
        label: name,
        icon: icon,
        value: _valueOf(page),
        onPressed: () => widget.onOpen(page),
      ),
    ),
  );
}
