// The window: the sidebar, the tabs over the active tab's view, the history sheet beside a
// page, and the palette above all (the notices sit above the routes, in the app). Each part listens only to what it shows
// (docs/05 §6, render scope).
import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../editor/page_blocks.dart';
import '../state/appearance.dart';
import '../state/page_actions.dart';
import '../state/page_paths.dart';
import '../state/page_views.dart';
import '../state/tabs_state.dart';
import '../state/workspace.dart';
import 'calendar/calendar_view.dart';
import 'confirm.dart';
import 'folder/folder_view.dart';
import 'github/admin_view.dart';
import 'github/code_view.dart';
import 'github/issues_view.dart';
import 'github/pulls_view.dart';
import 'github/run_detail.dart';
import 'github/runs_view.dart';
import 'held_layer.dart';
import 'history/history_sheet.dart';
import 'join_sheet.dart';
import 'keys.dart';
import 'layout.dart';
import 'kit/focus_area.dart';
import 'kit/key_areas.dart';
import 'kit/motion.dart';
import 'page/breadcrumbs.dart';
import 'page/look_names.dart';
import 'page/move_picker.dart';
import 'page/note_view.dart';
import 'page/page_access.dart';
import 'page/page_menu.dart';
import 'page/page_picker.dart';
import 'page/read_only_banner.dart';
import 'page/template_dialog.dart';
import 'palette/command_palette.dart';
import 'palette/palette_dialogs.dart';
import 'phone/phone_shell.dart';
import 'presence_marks.dart';
import 'settings/settings_view.dart';
import 'share_sheet.dart';
import 'spaces/changes_view.dart';
import 'sidebar/sidebar.dart';
import 'tabs/tab_strip.dart';
import 'tasks/new_task_dialog.dart';
import 'tasks/tasks_view.dart';
import 'title_morph.dart';
import 'kit/tokens.dart';
import 'vault_notice_stack.dart';
import 'vaults/vault_panel.dart';
import 'views/bin_view.dart';
import 'views/new_tab_view.dart';

// Under this window width the sidebar narrows, never below what its content needs.
const _wideWindow = 1280.0;
// The ems of a section's name kept in sight beside its heading's buttons.
const _headingNameEms = 8;
// The most of the window larger text may take from the page.
const _mostOfWindow = 0.375;

double sidebarWidth(BuildContext context, double window) {
  final name = MediaQuery.textScalerOf(context).scale(Font.small) * _headingNameEms;
  // A heading's fold, collapse, + and ⋯ buttons, and its name.
  final heading = math.min(4 * minHit(context) + name, window * _mostOfWindow);
  final least = math.max(Space.sidebarMin, heading);
  final wanted = window >= _wideWindow ? Space.sidebarMax : window * 0.27;
  return wanted.clamp(least, math.max(least, Space.sidebarMax));
}

// Ctrl (⌘) +1 to 8 show that tab, +9 the last.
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

// Ctrl (⌘) with these make the text larger, smaller, or the default size.
const _larger = [LogicalKeyboardKey.equal, LogicalKeyboardKey.add, LogicalKeyboardKey.numpadAdd];
const _smaller = [LogicalKeyboardKey.minus, LogicalKeyboardKey.numpadSubtract];
const _reset = [LogicalKeyboardKey.digit0, LogicalKeyboardKey.numpad0];

// Opens a page, its title flying from where it was clicked; a new tab opens as asked.
void openFromClick(Workspace workspace, String path, String title, [OpenIn where = OpenIn.here]) {
  if (where != OpenIn.here) {
    workspace.openPageIn(path, title, where);
    return;
  }
  titleMorph.launchFrom(path);
  workspace.openPage(path, title);
}

class Shell extends StatelessWidget {
  const Shell({super.key, required this.workspace});

  final Workspace workspace;

  void _open(String path, String title, [OpenIn where = OpenIn.here]) =>
      openFromClick(workspace, path, title, where);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final tabs = workspace.tabs;
    workspace.askFirst = (title, body, action) =>
        confirm(context, title: title, body: body, action: action);
    workspace.pickMoveTarget = (path) => showMovePicker(context, workspace, path);
    workspace.nameFromTemplate = (template, title) =>
        showTemplateDialog(context, workspace, template, title);
    workspace.addTask = () => addTask(context, workspace);
    workspace.addEvent = () => addEventToday(context, workspace);
    workspace.nextArea = onComputer(context) ? KeyAreas.maybeOf(context)?.next : null;
    workspace.shareWith = (path) => sharePage(context, workspace, path);
    workspace.chooseVaultFolder = onComputer(context)
        ? () => showVaultPanel(context, workspace, picking: true)
        : null;
    return CallbackShortcuts(
      bindings: {
        command(LogicalKeyboardKey.keyK): _togglePalette,
        command(LogicalKeyboardKey.keyN): workspace.newPage,
        command(LogicalKeyboardKey.keyT): () => tabs.open(const NewTabTarget()),
        command(LogicalKeyboardKey.keyT, shift: true): workspace.reopenTab,
        command(LogicalKeyboardKey.keyW): () => tabs.close(tabs.activeId.value),
        if (!isPhone(context)) command(LogicalKeyboardKey.backslash): workspace.sidebar.toggleShown,
        // Text size, as a browser's zoom: = or + larger, - smaller, 0 back to the default.
        for (final key in _larger) ...{
          command(key): () => _stepTextSize(1),
          command(key, shift: true): () => _stepTextSize(1),
        },
        for (final key in _smaller) command(key): () => _stepTextSize(-1),
        for (final key in _reset) command(key): _resetTextSize,
        // Ctrl+Tab on every platform, as browsers have it.
        const SingleActivator(LogicalKeyboardKey.tab, control: true): () => tabs.step(1),
        const SingleActivator(LogicalKeyboardKey.tab, control: true, shift: true): () =>
            tabs.step(-1),
        for (final (index, digit) in _digits.indexed)
          command(digit): () => tabs.showNumbered(index + 1),
        // Back and Forward through the tab's pages, as a browser's.
        if (appleKeys) ...{
          command(LogicalKeyboardKey.bracketLeft): workspace.goBack,
          command(LogicalKeyboardKey.bracketRight): workspace.goForward,
        } else ...{
          const SingleActivator(LogicalKeyboardKey.arrowLeft, alt: true): workspace.goBack,
          const SingleActivator(LogicalKeyboardKey.arrowRight, alt: true): workspace.goForward,
        },
        // Closes the history sheet wherever the focus is in the window.
        const SingleActivator(LogicalKeyboardKey.escape): () => workspace.history.value = null,
      },
      child: Focus(
        autofocus: true,
        // Holds the focus for the keys above; nothing for Tab to stop at.
        skipTraversal: true,
        child: ColoredBox(
          color: palette.page,
          child: ShareListener(
            workspace: workspace,
            child: isPhone(context)
                ? PhoneShell(workspace: workspace, onOpen: _open)
                : Listener(onPointerDown: _sideButton, child: _desktop()),
          ),
        ),
      ),
    );
  }

  // The mouse's back and forward buttons go back and forward too.
  void _sideButton(PointerDownEvent event) {
    if (event.buttons == kBackMouseButton) workspace.goBack();
    if (event.buttons == kForwardMouseButton) workspace.goForward();
  }

  Widget _desktop() => Stack(
    children: [
      LayoutBuilder(
        builder: (context, constraints) => Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            SidebarPane(
              shown: workspace.sidebar.shown,
              width: sidebarWidth(context, constraints.maxWidth),
              child: KeyArea(
                part: KeyPart.sidebar,
                child: FocusArea(
                  child: Sidebar(workspace: workspace, onOpen: _open),
                ),
              ),
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  KeyArea(
                    part: KeyPart.tabs,
                    label: 'Tabs',
                    child: FocusArea(
                      child: TabStrip(
                        tabs: workspace.tabs,
                        icons: workspace.sidebar,
                        sidebar: workspace.sidebar,
                      ),
                    ),
                  ),
                  Expanded(
                    child: Stack(
                      children: [
                        Positioned.fill(
                          child: KeyArea(
                            part: KeyPart.view,
                            label: 'Main view',
                            child: FocusArea(child: MainArea(workspace: workspace)),
                          ),
                        ),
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
      Positioned(left: 0, top: 0, child: JoinLayer(workspace: workspace)),
      Positioned(left: 0, top: 0, child: HeldLayer(workspace: workspace)),
    ],
  );

  void _stepTextSize(int by) {
    final appearance = workspace.appearance;
    final changed = appearance.stepSize(by);
    final size = sizeSpoken(appearance.size.value);
    workspace.notices.say(changed ? size : '$size is the ${by > 0 ? 'largest' : 'smallest'}');
  }

  void _resetTextSize() {
    workspace.appearance.setSize(defaultTextSize);
    workspace.notices.say(sizeSpoken(defaultTextSize));
  }

  void _togglePalette() {
    final palette = workspace.palette;
    palette.open.value ? palette.hide() : palette.show();
  }
}

// The sidebar and the line after it, sliding shut to the left or open again (instant under
// reduced motion). Shut, it leaves the tree, and the focus it held goes to the window.
class SidebarPane extends StatefulWidget {
  const SidebarPane({super.key, required this.shown, required this.width, required this.child});

  final ValueListenable<bool> shown;
  final double width;
  final Widget child;

  @override
  State<SidebarPane> createState() => _SidebarPaneState();
}

class _SidebarPaneState extends State<SidebarPane> {
  final _inside = FocusNode(debugLabel: 'Sidebar', skipTraversal: true);

  @override
  void initState() {
    super.initState();
    widget.shown.addListener(_toggled);
  }

  @override
  void didUpdateWidget(SidebarPane old) {
    super.didUpdateWidget(old);
    if (old.shown == widget.shown) return;
    old.shown.removeListener(_toggled);
    widget.shown.addListener(_toggled);
  }

  @override
  void dispose() {
    widget.shown.removeListener(_toggled);
    _inside.dispose();
    super.dispose();
  }

  // Hiding the sidebar with the focus in it hands the focus to the window, so the window's
  // shortcuts still reach it.
  void _toggled() {
    if (!widget.shown.value && _inside.hasFocus) Focus.maybeOf(context)?.requestFocus();
    setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final shown = widget.shown.value;
    final palette = Palette.of(context);
    return TweenAnimationBuilder<double>(
      tween: Tween(end: shown ? 1 : 0),
      duration: Motion.switchFor(context),
      curve: Motion.curve,
      builder: (context, open, child) => open == 0
          ? const SizedBox.shrink()
          : ClipRect(
              child: Align(alignment: Alignment.centerRight, widthFactor: open, child: child),
            ),
      child: ExcludeFocus(
        excluding: !shown,
        child: ExcludeSemantics(
          excluding: !shown,
          child: Focus(
            focusNode: _inside,
            canRequestFocus: false,
            child: SizedBox(
              width: widget.width + 1,
              height: double.infinity,
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Expanded(child: widget.child),
                  VerticalDivider(width: 1, thickness: 1, color: palette.border),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

// The active tab's view, crossfading (opacity only) as it changes; instant under reduced
// motion (docs/03 §4).
class MainArea extends StatelessWidget {
  const MainArea({super.key, required this.workspace, this.pageTools = true, this.empty});

  final Workspace workspace;
  // Whether a page has its header bar over it; a phone has its tools in the top bar.
  final bool pageTools;
  // What shows with nothing open; the New tab view by default.
  final Widget? empty;

  @override
  Widget build(BuildContext context) {
    final tabs = workspace.tabs;
    // Built outside the LayoutBuilder, so a resize rebuilds neither.
    final notices = ScrollbarTheme(
      // A computer's bar shows at rest too, as a notice may lie below the edge.
      data: ScrollbarTheme.of(context)
          .copyWith(thumbVisibility: const WidgetStatePropertyAll(true)),
      child: SingleChildScrollView(child: VaultNoticeStack(workspace: workspace)),
    );
    final view = Expanded(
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
    return Semantics(
      container: true,
      explicitChildNodes: true,
      child: LayoutBuilder(
        builder: (context, size) => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            // Above every view, outside their scrolling, so it stays in sight.
            VaultReadOnlyBanner(readOnly: workspace.vaultReadOnly),
            // The view keeps a third of the room; notices past the rest scroll.
            ConstrainedBox(
              constraints: BoxConstraints(maxHeight: size.maxHeight * 2 / 3),
              child: notices,
            ),
            view,
          ],
        ),
      ),
    );
  }

  Widget _view(TabTarget target) => switch (target) {
    PageTarget(:final path, :final title) => _page(path, title),
    NewTabTarget() =>
      empty ??
          NewTabView(
            workspace: workspace,
            onOpen: (path, title, [where = OpenIn.here]) =>
                openFromClick(workspace, path, title, where),
          ),
    SettingsTarget() => SettingsView(workspace: workspace),
    BinTarget(:final side) => BinView(workspace: workspace, side: side),
    CalendarTarget(:final only) => CalendarView(workspace: workspace, only: only),
    TasksTarget() => TasksView(workspace: workspace),
    ChangesTarget(:final slug, :final name) => ChangesView(
      workspace: workspace,
      slug: slug,
      name: name,
    ),
    IssuesTarget(:final section) => IssuesView(workspace: workspace, section: section),
    PullsTarget(:final section) => PullsView(workspace: workspace, section: section),
    CodeTarget(:final section, :final item) => CodeView(
      workspace: workspace,
      section: section,
      item: item,
    ),
    RunsTarget(:final section) => RunsView(workspace: workspace, section: section),
    RunDetailTarget(:final repo, :final run, :final workflow) => RunDetailView(
      workspace: workspace,
      repo: repo,
      run: run,
      workflow: workflow,
    ),
    AdminTarget(:final repo) => AdminView(workspace: workspace, repo: repo),
  };

  // Move to…'s choice for blocks of `page`: another page on its side.
  Future<({String path, String title})?> _blocksTarget(BuildContext context, String page) async {
    final picked = await showPagePicker(
      context,
      workspace,
      heading: 'Move to',
      action: 'Move to',
      allowed: (path) => sideOf(path) == sideOf(page) && path != page,
    );
    final path = picked?.path;
    return picked == null || path == null ? null : (path: path, title: picked.title);
  }

  // A page, under the reason it can't be changed when its space or share says so (the
  // vault's shows above every view), made again when that changes.
  Widget _page(String path, String title) =>
      PageAccess(workspace: workspace, path: path, page: (_) => _pageStack(path, title));

  // A space page its members may change tells them while it is being edited.
  Widget _reportingEditing(String path, Widget page) =>
      sideOf(path).startsWith('space:') && workspace.readOnlyReason(path) == null
      ? EditingReport(presence: workspace.presence, path: path, child: page)
      : page;

  // The page under its header bar, which stays while the page scrolls.
  Widget _pageStack(String path, String title) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      if (pageTools) _PageBar(workspace: workspace, path: path),
      Expanded(
        child: FocusArea(
          child: ValueListenableBuilder<PageMode>(
            valueListenable: workspace.views.of(path),
            builder: (context, view, _) => AnimatedSwitcher(
              duration: Motion.switchFor(context),
              switchInCurve: Motion.curve,
              switchOutCurve: Motion.curve,
              child: view == PageMode.document
                  ? PageLook(
                      key: const ValueKey(PageMode.document),
                      workspace: workspace,
                      path: path,
                      child: _reportingEditing(
                        path,
                        NoteView(
                          path: path,
                          title: title,
                          pages: workspace.pages,
                          backend: workspace.backend,
                          spelling: workspace.spelling,
                          // A link held with Ctrl (⌘), or middle-clicked, opens in a new tab.
                          onOpenPage: workspace.openPageIn,
                          notices: workspace.notices,
                          vaultChanges: workspace.vaultChanges,
                          around: PagesAround(
                            pick: (page) => _blocksTarget(context, page),
                            made: () => unawaited(workspace.refreshTrees()),
                            folds: workspace.headingFolds,
                          ),
                          readOnly: workspace.lockedByVault(path),
                          conflicts: workspace.conflicts,
                          syncWait: (
                            changes: workspace.syncChanges,
                            now: () => workspace.waitsToSync(path),
                          ),
                        ),
                      ),
                    )
                  // One key for every folder layout, so a layout change keeps the view's state.
                  : FolderView(
                      key: const ValueKey('folder'),
                      workspace: workspace,
                      path: path,
                      title: title,
                      view: view,
                    ),
            ),
          ),
        ),
      ),
    ],
  );
}

// A page's header bar: its trail on the left, History and ⋯ on the right.
class _PageBar extends StatelessWidget {
  const _PageBar({required this.workspace, required this.path});

  final Workspace workspace;
  final String path;

  @override
  Widget build(BuildContext context) => FocusArea(
    child: Padding(
      padding: const EdgeInsets.fromLTRB(Space.md, Space.sm, Space.md, 0),
      child: Row(
        children: [
          Expanded(
            child: Align(
              alignment: Alignment.centerLeft,
              child: Breadcrumbs(workspace: workspace, path: path),
            ),
          ),
          // Others editing it now.
          EditorsNote(editing: workspace.presence.editing, path: path),
          const SizedBox(width: Space.sm),
          PageTools(workspace: workspace, path: path),
        ],
      ),
    ),
  );
}

// The page in its font and text size (its own, else Settings'), at the notes' width
// (docs/03 §4). The size scales the page's text from the medium 16 px, on top of the
// system's text scale. A change rebuilds this and what reads the width, not the page.
class PageLook extends StatelessWidget {
  const PageLook({super.key, required this.workspace, required this.path, required this.child});

  final Workspace workspace;
  final String path;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final appearance = workspace.appearance;
    final fonts = workspace.pageFonts;
    return ListenableBuilder(
      listenable: Listenable.merge([
        appearance.font,
        appearance.size,
        appearance.width,
        fonts.of(path),
      ]),
      child: child,
      builder: (context, child) {
        final scale = fonts.sizeOf(path).pixels / TextSize.medium.pixels;
        final system = MediaQuery.textScalerOf(context);
        return NoteWidth(
          width: appearance.width.value.pixels,
          child: MediaQuery(
            data: MediaQuery.of(
              context,
            ).copyWith(textScaler: TextScaler.linear(system.scale(Font.body) / Font.body * scale)),
            child: DefaultTextStyle.merge(
              style: switch (fonts.fontOf(path)) {
                NoteFont.sans => const TextStyle(
                  fontFamily: Font.family,
                  fontFamilyFallback: Font.familyFallback,
                ),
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
          ),
        );
      },
    );
  }
}
