// The window: the sidebar, the tabs over the active tab's view, and the palette above all.
// Each part listens only to what it shows (docs/05 §6, render scope).
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../state/tabs_state.dart';
import '../state/workspace.dart';
import 'motion.dart';
import 'page/note_view.dart';
import 'palette/command_palette.dart';
import 'sidebar/sidebar.dart';
import 'tabs/tab_strip.dart';
import 'tokens.dart';
import 'views/simple_views.dart';

// Under this window width the sidebar narrows, never below 16 rem.
const _wideWindow = 1280.0;

double sidebarWidth(double window) => window >= _wideWindow
    ? Space.sidebarMax
    : (window * 0.3).clamp(Space.sidebarMin, Space.sidebarMax);

class Shell extends StatelessWidget {
  const Shell({super.key, required this.workspace});

  final Workspace workspace;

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
        const SingleActivator(LogicalKeyboardKey.keyW, control: true): () =>
            tabs.close(tabs.activeId.value),
        const SingleActivator(LogicalKeyboardKey.tab, control: true): () => tabs.step(1),
        const SingleActivator(LogicalKeyboardKey.tab, control: true, shift: true): () =>
            tabs.step(-1),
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
                      child: Sidebar(workspace: workspace),
                    ),
                    VerticalDivider(width: 1, thickness: 1, color: palette.border),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          TabStrip(tabs: tabs),
                          Expanded(child: MainArea(workspace: workspace)),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
              Positioned.fill(
                child: PaletteLayer(palette: workspace.palette, onOpen: workspace.openPage),
              ),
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
    PageTarget(:final path, :final title) => NoteView(
      path: path,
      title: title,
      pages: workspace.pages,
    ),
    NewTabTarget() => const NewTabView(),
    SettingsTarget() => const SettingsView(),
    BinTarget() => BinView(backend: workspace.backend),
  };
}
