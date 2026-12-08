// The window: the sidebar, the tabs over the active tab's view, the history sheet beside a
// page, and the palette and notices above all. Each part listens only to what it shows
// (docs/05 §6, render scope).
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../state/appearance.dart';
import '../state/page_views.dart';
import '../state/tabs_state.dart';
import '../state/workspace.dart';
import 'calendar/calendar_view.dart';
import 'confirm.dart';
import 'folder/folder_view.dart';
import 'github/admin_view.dart';
import 'github/issues_view.dart';
import 'history/history_sheet.dart';
import 'join_sheet.dart';
import 'layout.dart';
import 'motion.dart';
import 'notice_layer.dart';
import 'page/move_picker.dart';
import 'page/note_view.dart';
import 'page/page_menu.dart';
import 'palette/command_palette.dart';
import 'phone/phone_shell.dart';
import 'settings/settings_view.dart';
import 'share_sheet.dart';
import 'spaces/changes_view.dart';
import 'sidebar/sidebar.dart';
import 'tabs/tab_strip.dart';
import 'tasks/tasks_view.dart';
import 'title_morph.dart';
import 'tokens.dart';
import 'views/bin_view.dart';
import 'views/simple_views.dart';

// Under this window width the sidebar narrows, never below 16 rem.
const _wideWindow = 1280.0;

double sidebarWidth(double window) => window >= _wideWindow
    ? Space.sidebarMax
    : (window * 0.3).clamp(Space.sidebarMin, Space.sidebarMax);

// Ctrl+1 to 8 show that tab, Ctrl+9 the last.
const _digits = [
  LogicalKeyboardKey.digit1,
  LogicalKeyboardKey.digit2,
  LogicalKeyboardKey.digit3,
  LogicalKeyboardKey.digit4,
  LogicalKeyboardKey.digit5,
  LogicalKeyboardKey.digit6,
  LogicalKeyboardKey.digit7,
  LogicalKeyboardKey.digit8,
  LogicalKeyboardKey.digit9,
];

class Shell extends StatelessWidget {
  const Shell({super.key, required this.workspace});

  final Workspace workspace;

  // Opens a page, its title flying from where it was clicked.
  void _open(String path, String title) {
    titleMorph.launchFrom(path);
    workspace.openPage(path, title);
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final tabs = workspace.tabs;
    workspace.askFirst = (title, body, action) =>
        confirm(context, title: title, body: body, action: action);
    workspace.pickMoveTarget = (path) => showMovePicker(context, workspace, path);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.keyK, control: true): _togglePalette,
        const SingleActivator(LogicalKeyboardKey.keyK, meta: true): _togglePalette,
        const SingleActivator(LogicalKeyboardKey.keyT, control: true): () =>
            tabs.open(const NewTabTarget()),
        const SingleActivator(LogicalKeyboardKey.keyT, control: true, shift: true):
            workspace.reopenTab,
        const SingleActivator(LogicalKeyboardKey.keyW, control: true): () =>
            tabs.close(tabs.activeId.value),
        const SingleActivator(LogicalKeyboardKey.tab, control: true): () => tabs.step(1),
        const SingleActivator(LogicalKeyboardKey.tab, control: true, shift: true): () =>
            tabs.step(-1),
        for (final (index, digit) in _digits.indexed)
          SingleActivator(digit, control: true): () => tabs.showNumbered(index + 1),
        // Closes the history sheet wherever the focus is in the window.
        const SingleActivator(LogicalKeyboardKey.escape): () => workspace.history.value = null,
      },
      child: Focus(
        autofocus: true,
        child: ColoredBox(
          color: palette.page,
          child: ShareListener(
            workspace: workspace,
            child: isPhone(context)
                ? PhoneShell(workspace: workspace, onOpen: _open)
                : _desktop(palette),
          ),
        ),
      ),
    );
  }

  Widget _desktop(Palette palette) => Stack(
    children: [
      LayoutBuilder(
        builder: (context, constraints) => Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            SizedBox(
              width: sidebarWidth(constraints.maxWidth),
              child: Sidebar(workspace: workspace, onOpen: _open),
            ),
            VerticalDivider(width: 1, thickness: 1, color: palette.border),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  TabStrip(tabs: workspace.tabs),
                  Expanded(
                    child: Stack(
                      children: [
                        Positioned.fill(child: MainArea(workspace: workspace)),
                        Positioned.fill(child: HistoryLayer(workspace: workspace)),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
      Positioned.fill(
        child: PaletteLayer(palette: workspace.palette, onOpen: _open),
      ),
      Positioned.fill(
        child: NoticeLayer(notices: workspace.notices, importing: workspace.notionProgress),
      ),
      Positioned(left: 0, top: 0, child: JoinLayer(workspace: workspace)),
    ],
  );

  void _togglePalette() {
    final palette = workspace.palette;
    palette.open.value ? palette.hide() : palette.show();
  }
}

// The active tab's view, crossfading (opacity only) as it changes; instant under reduced
// motion (docs/03 §4).
class MainArea extends StatelessWidget {
  const MainArea({super.key, required this.workspace, this.pageTools = true, this.empty});

  final Workspace workspace;
  // Whether a page's History and menu float over it; a phone has them in its top bar.
  final bool pageTools;
  // What shows with nothing open; the New tab view by default.
  final Widget? empty;

  @override
  Widget build(BuildContext context) {
    final tabs = workspace.tabs;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      child: ValueListenableBuilder<TabTarget>(
        valueListenable: tabs.current,
        builder: (context, target, _) => AnimatedSwitcher(
          duration: Motion.switchFor(context),
          switchInCurve: Motion.curve,
          switchOutCurve: Motion.curve,
          layoutBuilder: (current, previous) =>
              Stack(fit: StackFit.expand, children: [...previous, ?current]),
          child: KeyedSubtree(key: ValueKey((tabs.activeId.value, target)), child: _view(target)),
        ),
      ),
    );
  }

  Widget _view(TabTarget target) => switch (target) {
    PageTarget(:final path, :final title) => Stack(
      children: [
        Positioned.fill(
          child: ValueListenableBuilder<PageMode>(
            valueListenable: workspace.views.of(path),
            builder: (context, view, _) => AnimatedSwitcher(
              duration: Motion.switchFor(context),
              switchInCurve: Motion.curve,
              switchOutCurve: Motion.curve,
              child: view == PageMode.document
                  ? _PageFont(
                      key: const ValueKey(PageMode.document),
                      appearance: workspace.appearance,
                      child: NoteView(
                        path: path,
                        title: title,
                        pages: workspace.pages,
                        backend: workspace.backend,
                        spelling: workspace.spelling,
                        onOpenPage: workspace.openPage,
                      ),
                    )
                  : FolderView(
                      key: ValueKey(view),
                      workspace: workspace,
                      path: path,
                      title: title,
                      view: view,
                    ),
            ),
          ),
        ),
        if (pageTools)
          Positioned(
            top: Space.sm,
            right: Space.md,
            child: PageTools(workspace: workspace, path: path),
          ),
      ],
    ),
    NewTabTarget() => empty ?? const NewTabView(),
    SettingsTarget() => SettingsView(workspace: workspace),
    BinTarget(:final side) => BinView(workspace: workspace, side: side),
    CalendarTarget() => CalendarView(workspace: workspace),
    TasksTarget() => TasksView(workspace: workspace),
    ChangesTarget(:final slug, :final name) => ChangesView(
      workspace: workspace,
      slug: slug,
      name: name,
    ),
    IssuesTarget() => IssuesView(workspace: workspace),
    AdminTarget(:final repo) => AdminView(workspace: workspace, repo: repo),
  };
}

// The page in the font chosen in Settings → Appearance.
class _PageFont extends StatelessWidget {
  const _PageFont({super.key, required this.appearance, required this.child});

  final Appearance appearance;
  final Widget child;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<NoteFont>(
    valueListenable: appearance.font,
    child: child,
    builder: (context, font, child) => DefaultTextStyle.merge(
      style: switch (font) {
        NoteFont.sans => const TextStyle(fontFamily: Font.family),
        NoteFont.serif => const TextStyle(
          fontFamily: Font.serif,
          fontFamilyFallback: Font.serifFallback,
        ),
        NoteFont.mono => const TextStyle(
          fontFamily: Font.mono,
          fontFamilyFallback: Font.monoFallback,
        ),
      },
      child: child!,
    ),
  );
}
