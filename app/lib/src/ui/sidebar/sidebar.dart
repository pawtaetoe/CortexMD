// The sidebar (docs/03 §4 item 0), on the desk: the notes folder and New page, Search, Calendar
// and Tasks, the page trees (Server, Shared with me and Spaces above Local while a server is
// open, each folding on its own), and the Bin and Settings at the foot. On a phone, whose
// bottom bar has the views, it is the Pages screen: a header over the trees.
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
import '../kit/app_scroll.dart';
import '../layout.dart';
import '../kit/focus_area.dart';
import '../kit/app_icon_button.dart';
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
import 'section_heading.dart';
import 'tree_row.dart';

part 'side_section.dart';
part 'sidebar_trees.dart';

class Sidebar extends StatelessWidget {
  const Sidebar({super.key, required this.workspace, required this.onOpen, this.phone = false});

  final Workspace workspace;
  // Opens a page, its title morphing from the row, or in a new tab as the click asked.
  final PageOpener onOpen;
  // The phone's Pages screen, on paper.
  final bool phone;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final current = workspace.tabs.current;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: phone ? 'Pages' : 'Sidebar',
      child: ColoredBox(
        color: phone ? palette.page : palette.sidebar,
        child: Padding(
          // The lists keep the right's room themselves, for their scrollbars.
          padding: EdgeInsets.fromLTRB(Space.snug, Space.sm, 0, phone ? 0 : Space.md),
          child: _KeepsRoom(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Padding(
                  padding: const EdgeInsets.only(right: ScrollGutter.width),
                  child: phone
                      ? _PhoneHeader(workspace: workspace)
                      : _Header(
                          vault: workspace.vaultName,
                          onVault: () => showVaultPanel(context, workspace),
                          onNewPage: () => workspace.newPage(),
                          templates: NewPageMenuButton(workspace: workspace),
                        ),
                ),
                if (!phone) ...[
                  const SizedBox(height: Space.xs),
                  _Views(
                    children: [
                      Tooltip(
                        message: 'Search (${keyLabel('K')})',
                        excludeFromSemantics: true,
                        child: FootRow(
                          icon: AppIcons.search,
                          label: 'Search',
                          open: false,
                          onPressed: workspace.palette.show,
                        ),
                      ),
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
                  ),
                  const SizedBox(height: Space.md),
                ],
                Expanded(
                  child: ScrollGutter(
                    child: _Trees(workspace: workspace, onOpen: onOpen, touch: isTouch(context)),
                  ),
                ),
                if (!phone) ...[
                  const SizedBox(height: Space.sm),
                  _Views(
                    children: [
                      // One Bin for every side; its view switches between them.
                      FootButton(
                        icon: AppIcons.bin,
                        label: 'Bin',
                        onPressed: () => workspace.openBin(),
                        current: current,
                        shows: (target) => target is BinTarget,
                      ),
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
              ],
            ),
          ),
        ),
      ),
    );
  }
}

// Keeps the height the header, the views, a row of the tree and the foot need, scrolling when
// a short window leaves less.
class _KeepsRoom extends StatelessWidget {
  const _KeepsRoom({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    const rows = 7;
    const gaps = Space.sm + 2 * Space.md + Space.xl;
    final least = rows * math.max(minHit(context), ems(context, 2.2)) + gaps;
    return LayoutBuilder(
      builder: (context, box) => SingleChildScrollView(
        primary: false,
        child: SizedBox(height: math.max(box.maxHeight, least), child: child),
      ),
    );
  }
}

// Share of the window's height a group of views may take before it scrolls.
const _viewsShare = 0.3;

// The views over or under the tree; in a short window with large text they scroll rather than
// overflow.
class _Views extends StatelessWidget {
  const _Views({required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(context).height * _viewsShare),
    child: FocusArea(
      child: ScrollGutter(
        child: SingleChildScrollView(
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: children),
        ),
      ),
    ),
  );
}

// The notes folder's initial on an ink disc.
class _VaultDisc extends StatelessWidget {
  const _VaultDisc(this.vault, {required this.size});

  final String vault;
  final double size;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      width: size,
      height: size,
      alignment: Alignment.center,
      decoration: BoxDecoration(color: palette.text, shape: BoxShape.circle),
      child: Text(
        vault.characters.firstOrNull?.toUpperCase() ?? '',
        textScaler: TextScaler.noScaling,
        style: TextStyle(
          fontSize: size / 2,
          height: 1,
          fontWeight: FontWeight.w700,
          color: palette.onAccent,
        ),
      ),
    );
  }
}

// A phone's: the folder's name, then the Bin and Settings, which its bottom bar leaves out. A
// phone's folder is the app's own, so there is no other to switch to.
class _PhoneHeader extends StatelessWidget {
  const _PhoneHeader({required this.workspace});

  final Workspace workspace;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final vault = workspace.vaultName;
    // Over a page the list is in a drawer, which closes as it leads elsewhere.
    void leave(VoidCallback open) {
      Scaffold.maybeOf(context)?.closeDrawer();
      open();
    }

    return Padding(
      padding: const EdgeInsets.only(left: Space.sm, bottom: Space.sm),
      child: Row(
        children: [
          ExcludeSemantics(child: _VaultDisc(vault, size: 28)),
          const SizedBox(width: Space.snug),
          Expanded(
            child: Semantics(
              header: true,
              child: Text(
                vault,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 20,
                  fontWeight: FontWeight.w700,
                  letterSpacing: -0.3,
                  color: palette.text,
                ),
              ),
            ),
          ),
          AppIconButton(
            label: 'Bin',
            onPressed: () => leave(workspace.openBin),
            icon: AppIcons.bin,
          ),
          AppIconButton(
            label: 'Settings',
            onPressed: () => leave(workspace.openSettings),
            icon: AppIcons.settings,
          ),
        ],
      ),
    );
  }
}

class _Header extends StatelessWidget {
  const _Header({
    required this.vault,
    required this.onVault,
    required this.onNewPage,
    required this.templates,
  });

  // The open folder's name; pressing it opens the folder switcher.
  final String vault;
  final VoidCallback onVault;
  final VoidCallback onNewPage;
  // The ▾ beside New page, which lists the templates.
  final Widget templates;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Row(
      children: [
        Expanded(
          child: Align(
            alignment: Alignment.centerLeft,
            child: Pressable(
              onPressed: onVault,
              label: 'Notes folder: $vault. Switch notes folder',
              child: ExcludeSemantics(
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    _VaultDisc(vault, size: 22),
                    const SizedBox(width: Space.sm),
                    Flexible(
                      child: Text(
                        vault,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: Font.ui,
                          fontWeight: FontWeight.w600,
                          color: palette.text,
                        ),
                      ),
                    ),
                    const SizedBox(width: Space.xs),
                    Icon(AppIcons.switcher, size: 14, color: palette.faint),
                  ],
                ),
              ),
            ),
          ),
        ),
        Tooltip(
          message: 'New page (${keyLabel('N')})',
          excludeFromSemantics: true,
          child: Pressable(
            onPressed: onNewPage,
            label: 'New page',
            padding: const EdgeInsets.all(7),
            child: Icon(AppIcons.newFile, size: 18, color: palette.muted),
          ),
        ),
        templates,
      ],
    );
  }
}

// A view the sidebar leads to, marked current while the active tab shows it (React's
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
