// Settings (docs/03 §4 item 11): Appearance, then the Server and, once paired, the account,
// its devices and people, then Share with, Spelling, Import, Advanced (folded: GitHub and agent
// tokens) and About, with updates on a computer.
import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show ScrollCacheExtent, ScrollDirection;

import '../../state/appearance.dart';
import '../../state/settings_part.dart';
import '../../state/workspace.dart';
import '../kit/buttons.dart';
import '../kit/choice_strip.dart';
import '../kit/motion.dart';
import '../layout.dart';
import '../page/look_names.dart';
import '../kit/tokens.dart';
import '../views/simple_views.dart';
import 'advanced_settings.dart';
import 'licences.dart';
import 'peers_settings.dart';
import 'server_settings.dart';
import 'settings_parts.dart';
import 'spelling_settings.dart';
import 'update_settings.dart';

// More than all of Settings is tall, even at large text sizes.
const _allBuilt = 20000.0;

// How long the part scrolled to is held at the top.
const _holdFor = Duration(seconds: 2);

class SettingsView extends StatefulWidget {
  const SettingsView({super.key, required this.workspace});

  final Workspace workspace;

  @override
  State<SettingsView> createState() => _SettingsViewState();
}

class _SettingsViewState extends State<SettingsView> {
  final _server = GlobalKey();
  final _about = GlobalKey();
  // Tells the Server section to open its sign-in form, once the view has scrolled to it.
  final _signIn = ValueNotifier<int>(0);
  // Tells Advanced that the Server section read or changed the sign-in.
  final _serverSeen = ValueNotifier<int>(0);

  // The part scrolled to, kept at the top for a moment while what is above it finishes
  // loading and grows.
  GlobalKey? _held;
  Timer? _holdTimer;
  // Every part is built, so the one asked for can be scrolled to; only until it is held.
  late var _reaching = _workspace.settingsPart.value != null;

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
    _holdTimer?.cancel();
    _signIn.dispose();
    _serverSeen.dispose();
    super.dispose();
  }

  // Scrolls to the part asked for, then does what it asks there.
  Future<void> _land() async {
    final part = _workspace.settingsPart.value;
    if (part == null || !mounted) return;
    _workspace.settingsPart.value = null;
    if (!_reaching) {
      setState(() => _reaching = true);
      await WidgetsBinding.instance.endOfFrame;
      if (!mounted) return;
    }
    await _scrollTo(part == SettingsPart.updates ? _about : _server);
    if (part == SettingsPart.signIn && mounted) _signIn.value++;
  }

  Future<void> _scrollTo(GlobalKey key) {
    final target = key.currentContext;
    if (target == null) {
      _release();
      return Future.value();
    }
    _held = key;
    _holdTimer?.cancel();
    _holdTimer = Timer(_holdFor, _release);
    return Scrollable.ensureVisible(
      target,
      duration: Motion.reduced(context) ? Duration.zero : Motion.reveal,
      curve: Motion.curve,
    );
  }

  void _release() {
    _holdTimer?.cancel();
    _held = null;
    if (_reaching && mounted) setState(() => _reaching = false);
  }

  // Of the settings list itself, not a field or strip inside it.
  bool _scrolled(ViewportNotificationMixin note) {
    final key = _held;
    if (key == null || note.depth != 0) return false;
    if (note is UserScrollNotification && note.direction != ScrollDirection.idle) {
      _release();
    } else if (note is ScrollMetricsNotification) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        final target = key.currentContext;
        if (mounted && _held == key && target != null) Scrollable.ensureVisible(target);
      });
    }
    return false;
  }

  @override
  Widget build(BuildContext context) {
    final workspace = _workspace;
    final palette = Palette.of(context);
    final appearance = workspace.appearance;
    return NotificationListener<ViewportNotificationMixin>(
      onNotification: _scrolled,
      child: _column(context, workspace, palette, appearance),
    );
  }

  Widget _column(
    BuildContext context,
    Workspace workspace,
    Palette palette,
    Appearance appearance,
  ) {
    return ViewColumn(
      title: 'Settings',
      cacheExtent: _reaching ? const ScrollCacheExtent.pixels(_allBuilt) : null,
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
        KeyedSubtree(
          key: _server,
          child: ServerSettings(
            workspace: workspace,
            signIn: _signIn,
            onState: (_) => _serverSeen.value++,
          ),
        ),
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
        AdvancedSettings(workspace: workspace, serverSeen: _serverSeen),
        SettingsSection(
          key: _about,
          title: 'About',
          children: [
            Text(
              'CortexMD ${workspace.backend.appVersion}',
              style: TextStyle(fontSize: Font.ui, color: palette.text),
            ),
            const SizedBox(height: Space.xs),
            Text(
              'Your pages are plain text files${isPhone(context) ? '' : ' in your notes folder'}, '
              'readable by any editor and by agents.',
              style: TextStyle(fontSize: Font.ui, height: 1.5, color: palette.muted),
            ),
            if (workspace.updates case final updates?) ...[
              const SizedBox(height: Space.sm),
              UpdateRows(updates: updates),
            ],
            const SizedBox(height: Space.sm),
            SettingsRow(
              label: 'Licences',
              detail: 'Of the fonts, icons and packages the app is built with.',
              child: LabelButton('Show licences', onPressed: () => showLicences(context)),
            ),
          ],
        ),
      ],
    );
  }
}
