// The app's root: the theme, then a quiet opening screen while app-core opens the vault,
// fading into the shell.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../core/backend.dart';
import '../state/appearance.dart';
import '../state/workspace.dart';
import 'motion.dart';
import 'pressable.dart';
import 'shell.dart';
import 'tokens.dart';

ThemeData _theme(Palette palette, Brightness brightness) => ThemeData(
  brightness: brightness,
  fontFamily: Font.family,
  scaffoldBackgroundColor: palette.page,
  colorScheme: ColorScheme.fromSeed(
    seedColor: palette.accent,
    brightness: brightness,
    surface: palette.page,
    primary: palette.accent,
  ),
  textSelectionTheme: TextSelectionThemeData(
    cursorColor: palette.accent,
    selectionColor: palette.linkLine.withAlpha(140),
  ),
);

class CortexMdApp extends StatefulWidget {
  const CortexMdApp({super.key, required this.start});

  // Starts app-core; slow on a vault's first open.
  final Future<Backend> Function() start;

  @override
  State<CortexMdApp> createState() => _CortexMdAppState();
}

class _CortexMdAppState extends State<CortexMdApp> {
  // The theme chosen in Settings, once the vault is open; the system's until then.
  ValueListenable<ThemeChoice>? _chosen;

  @override
  Widget build(BuildContext context) {
    final chosen = _chosen;
    return MaterialApp(
      title: 'CortexMD',
      debugShowCheckedModeBanner: false,
      theme: _theme(Palette.light, Brightness.light),
      darkTheme: _theme(Palette.dark, Brightness.dark),
      // Above the navigator, so dialogs and overlays take the chosen theme too.
      builder: (context, child) => chosen == null ? child! : Themed(theme: chosen, child: child!),
      home: Material(
        child: Boot(
          start: widget.start,
          onOpen: (workspace) => setState(() => _chosen = workspace.appearance.theme),
        ),
      ),
    );
  }
}

class Boot extends StatefulWidget {
  const Boot({super.key, required this.start, this.onOpen});

  final Future<Backend> Function() start;
  final ValueChanged<Workspace>? onOpen;

  @override
  State<Boot> createState() => _BootState();
}

class _BootState extends State<Boot> {
  Workspace? _workspace;
  String? _failure;
  late final AppLifecycleListener _lifecycle;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(onResume: () => _workspace?.backend.foreground());
    _open();
  }

  // The backend started once; a vault switch opens the window again over it.
  Backend? _backend;

  Future<void> _open() async {
    setState(() => _failure = null);
    try {
      final workspace = Workspace(_backend ??= await widget.start())..restart = _restart;
      await workspace.start();
      if (!mounted) return;
      setState(() => _workspace = workspace);
      widget.onOpen?.call(workspace);
    } on Object catch (error) {
      if (mounted) setState(() => _failure = failureWords(error));
    }
  }

  // Another vault opened: the shell fades to the opening screen and back over it, and the
  // old one's state goes once the new one shows.
  Future<void> _restart() async {
    final old = _workspace;
    setState(() => _workspace = null);
    await _open();
    old?.dispose();
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    _workspace?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final workspace = _workspace;
    return AnimatedSwitcher(
      duration: Motion.switchFor(context),
      child: workspace != null
          ? Shell(key: const ValueKey('shell'), workspace: workspace)
          : _Opening(failure: _failure, onRetry: _open),
    );
  }
}

// The theme chosen in Settings → Appearance over the system's: light or dark for all below.
class Themed extends StatelessWidget {
  const Themed({super.key, required this.theme, required this.child});

  final ValueListenable<ThemeChoice> theme;
  final Widget child;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<ThemeChoice>(
    valueListenable: theme,
    child: child,
    builder: (context, choice, child) {
      final media = MediaQuery.of(context);
      final brightness = switch (choice) {
        ThemeChoice.system => media.platformBrightness,
        ThemeChoice.light => Brightness.light,
        ThemeChoice.dark => Brightness.dark,
      };
      final palette = brightness == Brightness.dark ? Palette.dark : Palette.light;
      return MediaQuery(
        data: media.copyWith(platformBrightness: brightness),
        child: AnimatedTheme(
          data: _theme(palette, brightness),
          duration: Motion.reduced(context) ? Duration.zero : Motion.view,
          child: child!,
        ),
      );
    },
  );
}

class _Opening extends StatelessWidget {
  const _Opening({required this.failure, required this.onRetry});

  final String? failure;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final failure = this.failure;
    return ColoredBox(
      color: palette.page,
      child: Center(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 420),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                failure == null ? 'Opening your vault…' : 'Couldn’t open your vault.',
                style: TextStyle(fontSize: Font.body, color: palette.muted),
              ),
              if (failure != null) ...[
                const SizedBox(height: Space.sm),
                Text(
                  failure,
                  textAlign: TextAlign.center,
                  style: TextStyle(fontSize: Font.ui, color: palette.error),
                ),
                const SizedBox(height: Space.md),
                Pressable(
                  onPressed: onRetry,
                  child: Text(
                    'Try again',
                    style: TextStyle(fontSize: Font.ui, color: palette.link),
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}
