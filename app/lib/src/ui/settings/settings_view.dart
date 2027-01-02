// Settings (docs/03 §4 item 11) as short pages: a fixed list of them beside the open one, or,
// on a phone and in a narrow area, the list and then the page.
import 'package:flutter/material.dart';

import '../../state/settings_part.dart';
import '../../state/workspace.dart';
import '../kit/app_icon_button.dart';
import '../kit/app_icons.dart';
import '../kit/buttons.dart';
import '../kit/focus_area.dart';
import '../kit/motion.dart';
import '../kit/tokens.dart';
import '../layout.dart';
import 'agent_access_settings.dart';
import 'agents_settings.dart';
import 'github_settings.dart';
import 'licences.dart';
import 'look_settings.dart';
import 'people_settings.dart';
import 'server_settings.dart';
import 'settings_list.dart';
import 'settings_parts.dart';
import 'signed_in.dart';
import 'spelling_settings.dart';
import 'update_settings.dart';

// The list's width, and the narrowest area that holds a page beside it, in ems of its text.
const _listEms = 18.0;
const _besideEms = 46.0;

// How wide a page's rows get, in ems of its text.
const _pageEms = 43.0;

class SettingsView extends StatefulWidget {
  const SettingsView({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<SettingsView> createState() => _SettingsViewState();
}

class _SettingsViewState extends State<SettingsView> {
  // Tells the server's page to open its sign-in form, once it shows.
  final _signIn = ValueNotifier<int>(0);

  Workspace get _workspace => widget.workspace;

  @override
  void initState() {
    super.initState();
    _workspace.settingsPart.addListener(_land);
    // Asked for before the view showed.
    WidgetsBinding.instance.addPostFrameCallback((_) => _land());
  }

  @override
  void dispose() {
    _workspace.settingsPart.removeListener(_land);
    _signIn.dispose();
    super.dispose();
  }

  // Does what was asked for on the page that opens.
  Future<void> _land() async {
    final part = _workspace.settingsPart.value;
    if (part == null || !mounted) return;
    _workspace.settingsPart.value = null;
    await WidgetsBinding.instance.endOfFrame;
    if (part == SettingsPart.signIn && mounted) _signIn.value++;
  }

  void _open(SettingsPage? page) => _workspace.settingsPage.value = page;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final beside = !isPhone(context) && box.maxWidth >= ems(context, _besideEms);
      return ValueListenableBuilder<SettingsPage?>(
        valueListenable: _workspace.settingsPage,
        builder: (context, page, _) => beside ? _beside(page ?? SettingsPage.look) : _alone(page),
      );
    },
  );

  Widget _beside(SettingsPage page) => Row(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Container(
        width: ems(context, _listEms),
        decoration: BoxDecoration(
          border: BorderDirectional(end: BorderSide(color: Palette.of(context).border)),
        ),
        child: FocusArea(
          child: ListView(
            primary: false,
            padding: const EdgeInsets.fromLTRB(Space.xl, Space.xxl, Space.lg, Space.xl),
            children: [
              const Padding(
                padding: EdgeInsets.symmetric(horizontal: Space.sm),
                child: _Heading('Settings'),
              ),
              SettingsList(
                workspace: _workspace,
                inset: Space.sm,
                row: (each, name, icon) => SettingsListRow(
                  name: name,
                  icon: icon,
                  open: each == page.listed,
                  onPressed: () => _open(each),
                ),
              ),
            ],
          ),
        ),
      ),
      Expanded(child: _fading(_page(page, back: page.parent))),
    ],
  );

  // The list, or the page it opened; a phone names both in its top bar and goes back from there.
  Widget _alone(SettingsPage? page) {
    final bar = isPhone(context);
    return _fading(
      page == null
          ? _Screen(
              key: const ValueKey('list'),
              title: bar ? null : 'Settings',
              child: SettingsListScreen(workspace: _workspace, onOpen: _open),
            )
          : _page(page, back: page.parent, toList: page.parent == null, named: !bar),
    );
  }

  Widget _fading(Widget page) => AnimatedSwitcher(
    duration: Motion.switchFor(context),
    switchInCurve: Motion.curve,
    switchOutCurve: Motion.curve,
    layoutBuilder: (current, previous) =>
        Stack(fit: StackFit.expand, children: [...previous, ?current]),
    child: page,
  );

  Widget _page(
    SettingsPage page, {
    required SettingsPage? back,
    bool toList = false,
    bool named = true,
  }) => _Screen(
    key: ValueKey(page),
    title: named ? settingsPageName(_workspace, page) : null,
    backTo: back != null
        ? settingsPageName(_workspace, back)
        : toList
        ? 'Settings'
        : null,
    onBack: () => _open(back),
    child: _content(page),
  );

  Widget _content(SettingsPage page) => switch (page) {
    SettingsPage.account => ServerSettings(workspace: _workspace),
    SettingsPage.server => ServerSettings(workspace: _workspace, ownPage: true, signIn: _signIn),
    SettingsPage.devices => DevicesSettings(workspace: _workspace),
    SettingsPage.people => PeopleSettings(workspace: _workspace),
    SettingsPage.look => LookSettings(appearance: _workspace.appearance),
    SettingsPage.writing => SpellingSection(spelling: _workspace.spelling),
    SettingsPage.import => _ImportSettings(workspace: _workspace),
    SettingsPage.about => _AboutSettings(workspace: _workspace),
    SettingsPage.agents => AgentsSettings(workspace: _workspace),
    SettingsPage.localAgents => LocalAgentsSection(workspace: _workspace),
    SettingsPage.agentTokens => WhenSignedIn(
      workspace: _workspace,
      toDo: 'make tokens for agents',
      builder: (_, _) => AgentTokensSection(workspace: _workspace),
    ),
    SettingsPage.github => GitHubSettingsSection(workspace: _workspace),
  };
}

class _Heading extends StatelessWidget {
  const _Heading(this.words);

  final String words;

  @override
  Widget build(BuildContext context) => Semantics(
    header: true,
    child: Text(
      words,
      style: TextStyle(
        fontSize: Font.settingsTitle,
        fontWeight: FontWeight.w700,
        height: 1.35,
        letterSpacing: -0.3,
        color: Palette.of(context).text,
      ),
    ),
  );
}

// One page of Settings with its heading, scrolling on its own.
class _Screen extends StatelessWidget {
  const _Screen({super.key, required this.title, required this.child, this.backTo, this.onBack});

  // None where the phone's top bar names it and goes back.
  final String? title;
  final Widget child;
  // What Back leads to; null without one.
  final String? backTo;
  final VoidCallback? onBack;

  @override
  Widget build(BuildContext context) {
    final named = title != null;
    return FocusArea(
      child: LayoutBuilder(
        builder: (context, box) {
          final side = isPhone(context) ? Space.lg : Space.xxl + Space.lg;
          final spare = box.maxWidth - side - ems(context, _pageEms);
          return ListView(
            padding: EdgeInsetsDirectional.fromSTEB(
              side,
              named ? Space.xxl : Space.sm,
              spare > side ? spare : side,
              viewBottomRoom,
            ),
            children: [
              if (title case final title?) ...[
                Row(
                  children: [
                    if (backTo case final backTo?) ...[
                      // Its arrow in line with the words under it.
                      Transform.translate(
                        offset: const Offset(-Space.snug, 0),
                        child: AppIconButton(
                          icon: AppIcons.back,
                          label: 'Back to $backTo',
                          size: 20,
                          onPressed: onBack,
                        ),
                      ),
                    ],
                    Expanded(child: _Heading(title)),
                  ],
                ),
                const SizedBox(height: Space.xxs),
              ],
              child,
            ],
          );
        },
      ),
    );
  }
}

class _ImportSettings extends StatelessWidget {
  const _ImportSettings({required this.workspace});

  final Workspace workspace;

  @override
  Widget build(BuildContext context) => SettingsSection(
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
  );
}

class _AboutSettings extends StatelessWidget {
  const _AboutSettings({required this.workspace});

  final Workspace workspace;

  @override
  Widget build(BuildContext context) => SettingsSection(
    note:
        'Your pages are plain text files${isPhone(context) ? '' : ' in your notes folder'}, '
        'readable by any editor and by agents.',
    children: [
      SettingsRows([
        SettingsRow(
          label: 'Version',
          child: SettingsValue('CortexMD ${workspace.backend.appVersion}'),
        ),
        if (workspace.updates case final updates?) ...[
          UpdateRow(updates: updates),
          AutomaticUpdatesRow(updates: updates),
        ],
        SettingsRow(
          label: 'Licences',
          detail: 'Of the fonts, icons and packages the app is built with.',
          child: LabelButton('Show licences', onPressed: () => showLicences(context)),
        ),
      ]),
    ],
  );
}
