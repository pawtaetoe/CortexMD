// The sidebar (docs/03 §4 item 0): New page, the full-text search, the page trees (Server,
// Shared with me and Spaces above Local while a server is open, each folding on its own),
// and Settings at the foot, with the Bin there too when only Local shows.
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderSliver;

import '../../rust/api/tree.dart';
import '../../state/page_actions.dart';
import '../../state/sidebar_state.dart';
import '../../state/tabs_state.dart';
import '../../state/workspace.dart';
import '../keys.dart';
import '../kit/app_icons.dart';
import '../layout.dart';
import '../kit/focus_area.dart';
import '../kit/motion.dart';
import '../page/new_page_menu.dart';
import '../page/page_menu.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../spaces/space_dialogs.dart';
import '../kit/tokens.dart';
import '../vaults/vault_panel.dart';
import 'foot_row.dart';
import 'github_group.dart';
import 'pinned_section.dart';
import 'search_results.dart';
import 'section_heading.dart';
import 'tree_row.dart';

part 'side_section.dart';
part 'sidebar_trees.dart';

class Sidebar extends StatelessWidget {
  const Sidebar({super.key, required this.workspace, required this.onOpen, this.phone = false});

  final Workspace workspace;
  // Opens a page, its title morphing from the row, or in a new tab as the click asked.
  final PageOpener onOpen;
  // On a phone the bottom bar has the Calendar, Tasks and Settings.
  final bool phone;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final sidebar = workspace.sidebar;
    final current = workspace.tabs.current;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: phone ? 'Pages' : 'Sidebar',
      child: ColoredBox(
        color: palette.sidebar,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(Space.md, Space.lg, Space.md, Space.md),
          child: _KeepsRoom(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _Header(
                  vault: workspace.vaultName,
                  // A phone's vault is the app's own folder; there is no other to open.
                  onVault: phone ? null : () => showVaultPanel(context, workspace),
                  onNewPage: () => workspace.newPage(),
                  templates: NewPageMenuButton(workspace: workspace),
                ),
                const SizedBox(height: Space.md),
                _SearchField(onChanged: sidebar.search, phone: phone),
                const SizedBox(height: Space.md),
                // The search's results take the trees' place while the box holds words.
                Expanded(
                  child: ValueSelector<String, bool>(
                    listenable: sidebar.filter,
                    select: (query) => query.trim().isNotEmpty,
                    builder: (context, searching, _) => searching
                        ? SearchResultsList(
                            workspace: workspace,
                            onOpen: onOpen,
                            touch: isTouch(context),
                            skeleton: const _TreeSkeleton(),
                          )
                        : _Trees(workspace: workspace, onOpen: onOpen, touch: isTouch(context)),
                  ),
                ),
                Divider(height: Space.lg, thickness: 1, color: palette.border),
                _Foot(
                  children: [
                    if (!phone) ...[
                      FootButton(
                        icon: AppIcons.calendar,
                        label: 'Calendar',
                        onPressed: workspace.openCalendar,
                        current: current,
                        shows: (target) => target is CalendarTarget && target.only == null,
                      ),
                      FootButton(
                        icon: AppIcons.tasks,
                        label: 'Tasks',
                        onPressed: workspace.openTasks,
                        current: current,
                        shows: (target) => target is TasksTarget,
                      ),
                    ],
                    // One Bin for every side; its view switches between them.
                    FootButton(
                      icon: AppIcons.bin,
                      label: 'Bin',
                      onPressed: () => workspace.openBin(),
                      current: current,
                      shows: (target) => target is BinTarget,
                    ),
                    if (!phone)
                      FootButton(
                        icon: AppIcons.settings,
                        label: 'Settings',
                        onPressed: workspace.openSettings,
                        current: current,
                        shows: (target) => target is SettingsTarget,
                      ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

// Keeps the height the header, the search, a row of the tree and the foot need, scrolling when
// a keyboard over a short window leaves less.
class _KeepsRoom extends StatelessWidget {
  const _KeepsRoom({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    const rows = 4;
    // The gaps between them, and the line over the foot.
    const gaps = 2 * Space.md + Space.lg + Space.xxl;
    // Large text wraps the search hint onto more lines.
    final hint = ems(context, 1) > Font.ui ? ems(context, 3) : 0.0;
    final least = rows * math.max(minHit(context), ems(context, 2)) + gaps + hint;
    return LayoutBuilder(
      builder: (context, box) => SingleChildScrollView(
        primary: false,
        child: SizedBox(height: math.max(box.maxHeight, least), child: child),
      ),
    );
  }
}

// Share of the window's height the foot may take before it scrolls.
const _footShare = 0.4;

// The foot's buttons; in a short window with large text they scroll rather than overflow.
class _Foot extends StatelessWidget {
  const _Foot({required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * _footShare),
    child: FocusArea(
      child: SingleChildScrollView(
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: children),
      ),
    ),
  );
}

class _Header extends StatelessWidget {
  const _Header({
    required this.vault,
    required this.onVault,
    required this.onNewPage,
    required this.templates,
  });

  // The open vault's name; pressing it opens the vault switcher, where there is one.
  final String vault;
  final VoidCallback? onVault;
  final VoidCallback onNewPage;
  // The ▾ beside New page, which lists the templates.
  final Widget templates;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final name = Text(
      vault,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(
        fontSize: Font.ui,
        fontWeight: FontWeight.w600,
        letterSpacing: -0.2,
        color: palette.text,
      ),
    );
    final onVault = this.onVault;
    final newPage = Pressable(
      onPressed: onNewPage,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(AppIcons.newPage, size: 16, color: palette.muted),
          const SizedBox(width: 4),
          Flexible(
            child: Text(
              'New page',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: Font.ui, color: palette.text),
            ),
          ),
        ],
      ),
    );
    return LayoutBuilder(
      builder: (context, constraints) => Row(
        children: [
          Expanded(
            child: Align(
              alignment: Alignment.centerLeft,
              child: onVault == null
                  ? Padding(
                      padding: const EdgeInsets.only(left: Space.sm),
                      child: name,
                    )
                  : Pressable(
                      onPressed: onVault,
                      label: 'Notes folder: $vault. Switch notes folder',
                      child: ExcludeSemantics(
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Flexible(child: name),
                            const SizedBox(width: 2),
                            Icon(AppIcons.switcher, size: 14, color: palette.muted),
                          ],
                        ),
                      ),
                    ),
            ),
          ),
          // At most half the row, so large text shortens it rather than overflowing.
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: constraints.maxWidth / 2),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Flexible(child: newPage),
                templates,
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _SearchField extends StatelessWidget {
  const _SearchField({required this.onChanged, required this.phone});

  final ValueChanged<String> onChanged;
  // A phone has no shortcut to name.
  final bool phone;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final large = MediaQuery.textScalerOf(context).scale(Font.ui) > Font.ui;
    // The hint is no name for a screen reader once words are typed, so the box has its own.
    return Semantics(
      label: 'Search pages',
      child: TextField(
        onChanged: onChanged,
        style: TextStyle(fontSize: Font.ui, color: palette.text),
        decoration: InputDecoration(
          isDense: true,
          // Searches what pages say, not only their titles.
          // Large text drops the shortcut, and wraps rather than cutting off.
          hintText: phone || large ? 'Search pages' : 'Search pages · ${keyLabel('K')}',
          hintStyle: TextStyle(color: palette.faint),
          hintMaxLines: large ? 3 : 1,
          prefixIcon: Icon(AppIcons.search, size: 16, color: palette.faint),
          prefixIconConstraints: const BoxConstraints(minWidth: 32),
          filled: true,
          fillColor: palette.raised,
          contentPadding: const EdgeInsets.symmetric(horizontal: Space.md, vertical: Space.sm),
        ),
      ),
    );
  }
}

// A view at the sidebar's foot, marked current while the active tab shows it (React's
// `aria-current="page"`). Only its own mark listens to the tab, so a switch rebuilds the
// two buttons whose mark moved.
class FootButton extends StatelessWidget {
  const FootButton({
    super.key,
    required this.icon,
    required this.label,
    required this.onPressed,
    required this.current,
    required this.shows,
  });

  final IconData icon;
  final String label;
  final VoidCallback onPressed;
  // What the active tab shows, and whether that is this button's view.
  final ValueListenable<TabTarget> current;
  final bool Function(TabTarget target) shows;

  @override
  Widget build(BuildContext context) => ValueSelector<TabTarget, bool>(
    listenable: current,
    select: shows,
    builder: (context, open, _) =>
        FootRow(icon: icon, label: label, open: open, onPressed: onPressed),
  );
}
