// The phone layout (docs/03 §5, Phone Layout): one view at a time on a sheet over a
// bottom bar of Pages, Search, New, Calendar and Tasks; Settings and the Bin open from the
// Pages screen. Pages has a top bar whose button opens the page tree in a drawer, or
// goes back once the page has somewhere to go back to; with nothing open the tree is the view
// itself. The bottom bar steps aside while the keyboard is up, and Back walks out
// of Search, the drawer, the other places and the pages opened one from another before it
// leaves the app from the page list.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../state/page_paths.dart';
import '../../state/phone_nav.dart';
import '../../state/tabs_state.dart';
import '../../state/workspace.dart';
import '../held_layer.dart';
import '../history/history_sheet.dart';
import '../join_sheet.dart';
import '../kit/app_icons.dart';
import '../layout.dart';
import '../kit/app_icon_button.dart';
import '../kit/motion.dart';
import '../kit/notice_room.dart';
import '../page/breadcrumbs.dart';
import '../page/new_page_menu.dart';
import '../page/page_menu.dart';
import '../palette/command_palette.dart';
import '../kit/popup.dart';
import '../presence_marks.dart';
import '../kit/pressable.dart';
import '../share/share_dialog.dart';
import '../settings/settings_list.dart';
import '../shell.dart';
import '../sidebar/sidebar.dart';
import '../kit/tokens.dart';
import 'bottom_nav.dart';
import 'capture_sheet.dart';

// The drawer's width: most of the screen, as Material's navigation drawer.
const _drawerWidth = 320.0;
const _sheetCorner = Radius.circular(18);

class PhoneShell extends StatefulWidget {
  const PhoneShell({super.key, required this.workspace, required this.onOpen});

  final Workspace workspace;
  final PageOpener onOpen;

  @override
  State<PhoneShell> createState() => _PhoneShellState();
}

class _PhoneShellState extends State<PhoneShell> {
  final _scaffold = GlobalKey<ScaffoldState>();

  PhoneNav get _nav => widget.workspace.phoneNav;

  @override
  void initState() {
    super.initState();
    _nav.shown = true;
  }

  @override
  void dispose() {
    _nav.shown = false;
    super.dispose();
  }

  // A row in the drawer opens its page and puts the drawer away; a phone has no tabs, so
  // every page opens here.
  void _openFromDrawer(String path, String title, [OpenIn _ = OpenIn.here]) {
    _scaffold.currentState?.closeDrawer();
    widget.onOpen(path, title);
  }

  void _openDrawer() => _scaffold.currentState?.openDrawer();

  // Pages again opens its list; the others have nothing more to show.
  void _reselected(Destination place) {
    if (place == Destination.pages) _openDrawer();
  }

  // What New makes: a page, a line on today's page, or a page from a template.
  List<MenuItem?> _makes() {
    final workspace = widget.workspace;
    return [
      MenuEntry('New page', () => workspace.newPage(), icon: AppIcons.newFile),
      MenuEntry(
        'Quick capture',
        () => showCaptureSheet(context, workspace),
        icon: AppIcons.capture,
        hint: 'Adds a line to today’s page',
      ),
      if (workspace.nameFromTemplate != null) ...templateEntries(workspace),
    ];
  }

  void _back() {
    final scaffold = _scaffold.currentState;
    if (scaffold?.isDrawerOpen ?? false) {
      scaffold!.closeDrawer();
    } else if (widget.workspace.palette.open.value) {
      widget.workspace.palette.hide();
    } else if (widget.workspace.history.value != null) {
      widget.workspace.history.value = null;
    } else if (_nav.current.value == Destination.settings) {
      _leaveSettings(widget.workspace);
    } else if (_nav.current.value != Destination.pages) {
      _nav.go(Destination.pages);
    } else if (widget.workspace.tabs.current.value is NewTabTarget) {
      // Only the page list leaves the app.
      SystemNavigator.pop();
    } else if (widget.workspace.tabs.canGoBack.value) {
      widget.workspace.goBack();
    } else {
      widget.workspace.tabs.show(const NewTabTarget());
    }
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final workspace = widget.workspace;
    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (popped, _) {
        if (!popped) _back();
      },
      child: Scaffold(
        key: _scaffold,
        backgroundColor: palette.sidebar,
        drawer: Drawer(
          width: _drawerWidth,
          backgroundColor: palette.page,
          shape: const RoundedRectangleBorder(
            borderRadius: BorderRadiusDirectional.horizontal(end: _sheetCorner),
          ),
          child: SafeArea(
            right: false,
            child: Sidebar(workspace: workspace, onOpen: _openFromDrawer, phone: true),
          ),
        ),
        body: _PhoneSheet(
          child: Stack(
            children: [
              Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  _PagesBar(workspace: workspace, onOpenList: _openDrawer),
                  Expanded(
                    child: Stack(
                      children: [
                        Positioned.fill(
                          child: MainArea(
                            workspace: workspace,
                            pageTools: false,
                            empty: Sidebar(
                              workspace: workspace,
                              onOpen: widget.onOpen,
                              phone: true,
                            ),
                          ),
                        ),
                        Positioned.fill(child: HistoryLayer(workspace: workspace)),
                      ],
                    ),
                  ),
                ],
              ),
              Positioned.fill(
                child: PaletteLayer(
                  palette: workspace.palette,
                  onOpen: widget.onOpen,
                  fullScreen: true,
                ),
              ),
              Positioned(left: 0, top: 0, child: JoinLayer(workspace: workspace)),
              Positioned(left: 0, top: 0, child: HeldLayer(workspace: workspace)),
            ],
          ),
        ),
        // The notices rise above the bar, as it keeps its room.
        bottomNavigationBar: NoticeRoom(
          child: _AboveKeyboard(
            child: BottomNav(
              nav: _nav,
              onReselect: _reselected,
              onNew: (button) => showMenuFrom(button, _makes()),
              onReadOnly: () => workspace.notices.say(readOnlyVaultHint),
              readOnly: workspace.vaultReadOnly,
            ),
          ),
        ),
      ),
    );
  }
}

// Up from a page of Settings to the one it opened from or the list, then out to Pages.
void _leaveSettings(Workspace workspace) {
  final page = workspace.settingsPage;
  page.value == null ? workspace.phoneNav.go(Destination.pages) : page.value = page.value?.parent;
}

// The sheet of paper the phone's view is on, from the top of the screen down to the bar.
class _PhoneSheet extends StatelessWidget {
  const _PhoneSheet({required this.child});

  final Widget child;

  static const _corners = BorderRadius.vertical(bottom: _sheetCorner);

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return DecoratedBox(
      decoration: BoxDecoration(
        color: palette.page,
        borderRadius: _corners,
        boxShadow: Elevation.lift(palette),
      ),
      child: ClipRRect(
        borderRadius: _corners,
        child: SafeArea(bottom: false, child: child),
      ),
    );
  }
}

// Shows its child unless the keyboard is up, so typing gets the whole screen; the only
// widget the keyboard's rise rebuilds. The child sinks and fades out as the keyboard comes
// and back as it goes, while it keeps its room until it has gone: the page above takes the
// larger of that and the keyboard's own, so it moves once.
class _AboveKeyboard extends StatelessWidget {
  const _AboveKeyboard({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final up = MediaQuery.viewInsetsOf(context).bottom > 0;
    return AnimatedSwitcher(
      duration: Motion.switchFor(context),
      switchInCurve: Motion.curve,
      switchOutCurve: Motion.curve,
      transitionBuilder: (child, animation) => FadeTransition(
        opacity: animation,
        child: SlideTransition(
          position: Tween(begin: const Offset(0, 1), end: Offset.zero).animate(animation),
          child: child,
        ),
      ),
      child: up ? const SizedBox.shrink() : child,
    );
  }
}

// Pages' top bar: the button that opens the page tree, the open page's title, and its
// Share, History and menu, with who else is editing a space page on a line under them. Other
// places draw their own headings.
class _PagesBar extends StatelessWidget {
  const _PagesBar({required this.workspace, required this.onOpenList});

  final Workspace workspace;
  final VoidCallback onOpenList;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueListenableBuilder<TabTarget>(
      valueListenable: workspace.tabs.current,
      builder: (context, target, _) {
        // With nothing open the tree is the view, and needs no bar above it.
        final pages = const {
          Destination.pages,
          Destination.settings,
        }.contains(destinationOf(target));
        if (!pages || target is NewTabTarget) {
          return const SizedBox.shrink();
        }
        final path = target is PageTarget ? target.path : null;
        return Padding(
          padding: const EdgeInsets.symmetric(horizontal: Space.xs),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SizedBox(height: touchTarget + Space.xs, child: _barRow(palette, target, path)),
              // A space page keeps a line under its title for who else is editing it; it
              // fades in at its full height.
              Reveal(
                open: path != null && sideOf(path).startsWith('space:'),
                child: Padding(
                  padding: const EdgeInsets.only(
                    left: kMinInteractiveDimension,
                    right: Space.sm,
                    bottom: Space.xs,
                  ),
                  child: Align(
                    alignment: Alignment.centerLeft,
                    child: EditorsNote(
                      editing: workspace.presence.editing,
                      path: path ?? '',
                      asLine: true,
                    ),
                  ),
                ),
              ),
            ],
          ),
        );
      },
    );
  }

  Widget _barRow(Palette palette, TabTarget target, String? path) => Row(
    children: [
      // Back while there is somewhere to go back to, else the page list's button.
      ValueListenableBuilder<bool>(
        valueListenable: workspace.tabs.canGoBack,
        builder: (context, canGoBack, _) => AnimatedSwitcher(
          duration: Motion.switchFor(context),
          switchInCurve: Motion.curve,
          switchOutCurve: Motion.curve,
          child: canGoBack || target is SettingsTarget
              ? AppIconButton(
                  key: const ValueKey('back'),
                  label: 'Back',
                  onPressed: target is SettingsTarget
                      ? () => _leaveSettings(workspace)
                      : workspace.goBack,
                  icon: AppIcons.back,
                )
              : AppIconButton(
                  key: const ValueKey('pages'),
                  label: 'Pages',
                  onPressed: onOpenList,
                  icon: AppIcons.sidebarShow,
                ),
        ),
      ),
      // The page's parent, then its title.
      Expanded(
        child: Row(
          children: [
            if (path != null)
              Flexible(
                child: ParentCrumb(workspace: workspace, path: path),
              ),
            Flexible(
              child: ValueListenableBuilder(
                valueListenable: workspace.settingsPage,
                builder: (context, _, _) => Text(
                  _barTitle(target),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: Font.body,
                    fontWeight: FontWeight.w600,
                    color: palette.text,
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
      if (path != null) ...[
        AppIconButton(label: 'History', onPressed: workspace.openHistory, icon: AppIcons.history),
        if (canShare(path))
          Builder(
            builder: (button) => AppIconButton(
              label: 'Share',
              onPressed: () => showShareDialog(button, workspace, path),
              icon: AppIcons.share,
            ),
          ),
        Builder(
          builder: (button) => Pressable(
            onPressed: () => showMenuFrom(button, pageMenu(button, workspace, path)),
            label: 'Page menu',
            padding: const EdgeInsets.all(Space.md),
            child: Icon(AppIcons.more, size: 20, color: palette.muted),
          ),
        ),
      ],
    ],
  );

  String _barTitle(TabTarget target) => switch (target) {
    PageTarget(:final path, :final title) =>
      workspace.sidebar.titleOf(path) ?? (title.isEmpty ? 'Untitled' : title),
    BinTarget() => 'Bin',
    SettingsTarget() => switch (workspace.settingsPage.value) {
      null => 'Settings',
      final page => settingsPageName(workspace, page),
    },
    ChangesTarget(:final name) => 'Changes in $name',
    AdminTarget() => 'Manage repository',
    IssuesTarget() => 'Issues',
    PullsTarget() => 'Pull requests',
    CodeTarget() => 'Code',
    RunsTarget() => 'CI runs',
    RunDetailTarget(:final run) => 'Run #$run',
    _ => '',
  };
}
