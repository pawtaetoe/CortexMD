// The window: the sidebar, the tabs over the active tab's view, the history sheet beside a
// page, and the palette and notices above all. Each part listens only to what it shows
// (docs/05 §6, render scope).
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../state/appearance.dart';
import '../state/tabs_state.dart';
import '../state/workspace.dart';
import 'history/history_sheet.dart';
import 'motion.dart';
import 'notice_layer.dart';
import 'page/note_view.dart';
import 'palette/command_palette.dart';
import 'pressable.dart';
import 'settings/settings_view.dart';
import 'sidebar/sidebar.dart';
import 'tabs/tab_strip.dart';
import 'title_morph.dart';
import 'tokens.dart';
import 'views/bin_view.dart';
import 'views/simple_views.dart';

// Under this window width the sidebar narrows, never below 16 rem.
const _wideWindow = 1280.0;

double sidebarWidth(double window) => window >= _wideWindow
    ? Space.sidebarMax
    : (window * 0.3).clamp(Space.sidebarMin, Space.sidebarMax);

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
        // Closes the history sheet wherever the focus is in the window.
        const SingleActivator(LogicalKeyboardKey.escape): () => workspace.history.value = null,
      },
      child: Focus(
        autofocus: true,
        child: ColoredBox(
          color: palette.page,
          child: Stack(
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
                          TabStrip(tabs: tabs),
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
              Positioned.fill(child: NoticeLayer(notices: workspace.notices)),
            ],
          ),
        ),
      ),
    );
  }

  void _togglePalette() {
    final palette = workspace.palette;
    palette.open.value ? palette.hide() : palette.show();
  }
}

// The active tab's view, crossfading (opacity only) as it changes; instant under reduced
// motion (docs/03 §4).
class MainArea extends StatelessWidget {
  const MainArea({super.key, required this.workspace});

  final Workspace workspace;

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
          child: _PageFont(
            appearance: workspace.appearance,
            child: NoteView(
              path: path,
              title: title,
              pages: workspace.pages,
              backend: workspace.backend,
            ),
          ),
        ),
        Positioned(
          top: Space.sm,
          right: Space.md,
          child: _PageTools(onHistory: workspace.openHistory),
        ),
      ],
    ),
    NewTabTarget() => const NewTabView(),
    SettingsTarget() => SettingsView(workspace: workspace),
    BinTarget(:final side) => BinView(workspace: workspace, side: side),
  };
}

// The page in the font chosen in Settings → Appearance.
class _PageFont extends StatelessWidget {
  const _PageFont({required this.appearance, required this.child});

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

class _PageTools extends StatelessWidget {
  const _PageTools({required this.onHistory});

  final VoidCallback onHistory;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Pressable(
      onPressed: onHistory,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(Icons.history, size: 15, color: palette.muted),
          const SizedBox(width: 4),
          Text(
            'History',
            style: TextStyle(fontSize: Font.ui - 1, color: palette.muted),
          ),
        ],
      ),
    );
  }
}
