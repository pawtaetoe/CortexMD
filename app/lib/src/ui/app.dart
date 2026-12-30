// The app's root: the theme, then a quiet opening screen while app-core opens the vault,
// fading into the shell.
import 'dart:async';
import 'dart:ui' show AppExitResponse;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../core/backend.dart';
import '../state/appearance.dart';
import '../state/updates.dart';
import '../state/workspace.dart';
import 'close_guard.dart';
import 'kit/app_progress.dart';
import 'kit/focus_area.dart';
import 'kit/key_areas.dart';
import 'kit/motion.dart';
import 'kit/notice_layer.dart';
import 'layout.dart';
import 'kit/pressable.dart';
import 'shell.dart';
import 'kit/tokens.dart';
import 'vaults/vault_panel.dart';
import 'kit/app_scroll.dart';

// A tooltip in the page's ink on the text colour, a hover's pause before it, and a long press
// on a touch screen.
TooltipThemeData _tooltip(Palette palette) => TooltipThemeData(
  decoration: BoxDecoration(color: palette.text, borderRadius: BorderRadius.circular(Space.radius)),
  textStyle: TextStyle(
    fontFamily: Font.family,
    fontFamilyFallback: Font.familyFallback,
    fontSize: Font.small,
    color: palette.page,
  ),
  padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: Space.xs),
  margin: const EdgeInsets.all(Space.sm),
  waitDuration: const Duration(milliseconds: 500),
  triggerMode: TooltipTriggerMode.longPress,
);

// A text field with no look of its own: a hairline outline that turns to the focus colour,
// the faint hint and the error ink. A field that sets its own border, or none, keeps it.
InputDecorationTheme _field(Palette palette) {
  OutlineInputBorder outline(Color colour, [double width = 1]) => OutlineInputBorder(
    borderRadius: BorderRadius.circular(Space.radius),
    borderSide: BorderSide(color: colour, width: width),
  );
  return InputDecorationTheme(
    isDense: true,
    hintStyle: TextStyle(color: palette.faint),
    errorStyle: TextStyle(fontSize: Font.small, color: palette.error),
    border: WidgetStateInputBorder.resolveWith(
      (states) => states.contains(WidgetState.error)
          ? outline(palette.error)
          : states.contains(WidgetState.focused)
          ? outline(palette.focus, 2)
          : outline(palette.fieldLine),
    ),
  );
}

ThemeData _theme(Palette palette, Brightness brightness) => ThemeData(
  brightness: brightness,
  fontFamily: Font.family,
  fontFamilyFallback: Font.familyFallback,
  scaffoldBackgroundColor: palette.page,
  // Monochrome, so no derived role picks up a hue.
  colorScheme: ColorScheme.fromSeed(
    seedColor: palette.accent,
    dynamicSchemeVariant: DynamicSchemeVariant.monochrome,
    brightness: brightness,
    surface: palette.page,
    onSurface: palette.text,
    onSurfaceVariant: palette.muted,
    primary: palette.accent,
    onPrimary: palette.onAccent,
    outline: palette.outline,
    outlineVariant: palette.border,
    error: palette.error,
  ),
  textSelectionTheme: TextSelectionThemeData(
    cursorColor: palette.accent,
    selectionColor: palette.selected,
  ),
  tooltipTheme: _tooltip(palette),
  inputDecorationTheme: _field(palette),
);

class CortexMdApp extends StatefulWidget {
  const CortexMdApp({super.key, required this.start, this.updates});

  // Starts app-core; slow on a vault's first open.
  final Future<Backend> Function() start;
  // Desktop updates over the started backend; none on a phone or in tests.
  final UpdateController Function(Backend backend)? updates;

  @override
  State<CortexMdApp> createState() => _CortexMdAppState();
}

class _CortexMdAppState extends State<CortexMdApp> {
  // The theme chosen in Settings, once the vault is open; the system's until then.
  ValueListenable<ThemeChoice>? _chosen;
  // The open vault's workspace, whose notices show above every route; none while it restarts.
  Workspace? _workspace;

  @override
  Widget build(BuildContext context) {
    final chosen = _chosen;
    final workspace = _workspace;
    return MaterialApp(
      title: 'CortexMD',
      debugShowCheckedModeBanner: false,
      scrollBehavior: const AppScrollBehavior(),
      theme: _theme(Palette.light, Brightness.light),
      darkTheme: _theme(Palette.dark, Brightness.dark),
      // Above the navigator, so dialogs and overlays take the chosen theme too, and the
      // notices show over their backdrops. The navigator takes the area's way of moving the
      // focus, so dialogs scroll to what Tab reaches too.
      builder: (context, child) {
        final hosted = KeyAreas(
          child: NoticeHost(
            notices: workspace?.notices,
            importing: workspace?.notionProgress,
            child: FocusArea(child: child!),
          ),
        );
        return chosen == null ? hosted : Themed(theme: chosen, child: hosted);
      },
      home: Material(
        child: Boot(
          start: widget.start,
          updates: widget.updates,
          onWorkspace: (workspace) => setState(() {
            _workspace = workspace;
            if (workspace != null) _chosen = workspace.appearance.theme;
          }),
        ),
      ),
    );
  }
}

class Boot extends StatefulWidget {
  const Boot({super.key, required this.start, this.updates, this.onWorkspace});

  final Future<Backend> Function() start;
  final UpdateController Function(Backend backend)? updates;
  // The workspace once it is open, and null as a vault switch takes it down.
  final ValueChanged<Workspace?>? onWorkspace;

  @override
  State<Boot> createState() => _BootState();
}

class _BootState extends State<Boot> {
  Workspace? _workspace;
  // The workspace that failed to start, which the folder switcher opens over.
  Workspace? _failed;
  String? _failure;
  late final AppLifecycleListener _lifecycle;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(
      onResume: () {
        _workspace?.backend.foreground();
        _workspace?.dayClock.check();
      },
      // A phone may end a hidden app without a word. The fields, told of it after this, keep
      // what was typed in them first.
      onHide: () => scheduleMicrotask(() {
        _workspace?.pages.saveAll();
        _workspace?.keepReviews();
      }),
      onExitRequested: () async =>
          await _mayClose() ? AppExitResponse.exit : AppExitResponse.cancel,
    );
    _open();
  }

  // The answer being worked out, which closing again while it asks shares.
  Future<bool>? _closing;

  Future<bool> _mayClose() async {
    final workspace = _workspace;
    if (workspace == null) return true;
    return _closing ??= mayClose(context, workspace).whenComplete(() => _closing = null);
  }

  // The backend started once; a vault switch opens the window again over it.
  Backend? _backend;
  // Started with the backend and kept across vaults.
  UpdateController? _updates;

  // `before` is the workspace of the vault just left. What waits for an answer goes on waiting
  // after it, and app-core says so only when it changes.
  Future<void> _open([Workspace? before]) async {
    setState(() => _failure = null);
    final held = (before ?? _failed)?.vaultNotices.held.value;
    _failed?.dispose();
    _failed = null;
    Workspace? workspace;
    try {
      final backend = _backend ??= await widget.start();
      if (!mounted) return;
      _updates ??= widget.updates?.call(backend)?..start();
      workspace = Workspace(backend)
        ..restart = _restart
        ..mayClose = _mayClose
        ..updates = _updates
        ..vaultNotices.held.value = held ?? const [];
      await workspace.start();
      if (!mounted) return;
      setState(() => _workspace = workspace);
      widget.onWorkspace?.call(workspace);
    } on Object catch (error) {
      if (!mounted) return;
      _failed = workspace;
      setState(() => _failure = failureWords(error));
    }
  }

  // Another vault opened: the shell fades to the opening screen and back over it, and the
  // old one's state goes once the new one shows.
  Future<void> _restart() async {
    final old = _workspace;
    setState(() => _workspace = null);
    widget.onWorkspace?.call(null);
    await _open(old);
    old?.dispose();
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    _updates?.dispose();
    _failed?.dispose();
    _workspace?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final workspace = _workspace;
    final failed = _failed;
    return AnimatedSwitcher(
      duration: Motion.switchFor(context),
      child: workspace != null
          ? Shell(key: const ValueKey('shell'), workspace: workspace)
          : _Opening(
              failure: _failure,
              onRetry: _open,
              // Only on a computer, where the notes are a folder to pick.
              onChoose: failed == null || !onComputer(context)
                  ? null
                  : () => showVaultPanel(context, failed, picking: true),
            ),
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

// How long an open runs before a spinner says it is still going; a quick one never shows it.
const _slowOpen = Duration(milliseconds: 400);
const _spinner = 16.0;

// A small spinner fading in; a still arc under reduced motion.
class _Spinner extends StatelessWidget {
  const _Spinner({required this.colour});

  final Color colour;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
    tween: Tween(begin: 0, end: 1),
    duration: Motion.view,
    builder: (context, opacity, child) => Opacity(opacity: opacity, child: child),
    child: AppProgress.spinner(size: _spinner, color: colour),
  );
}

class _Opening extends StatefulWidget {
  const _Opening({required this.failure, required this.onRetry, required this.onChoose});

  final String? failure;
  final VoidCallback onRetry;
  // Opens the folder switcher at the picker; null where the notes aren't a folder to pick.
  final VoidCallback? onChoose;

  @override
  State<_Opening> createState() => _OpeningState();
}

class _OpeningState extends State<_Opening> {
  Timer? _timer;
  var _slow = false;

  @override
  void initState() {
    super.initState();
    if (widget.failure == null) _wait();
  }

  @override
  void didUpdateWidget(_Opening old) {
    super.didUpdateWidget(old);
    // Trying again starts a new wait.
    if (widget.failure == null && old.failure != null) _wait();
    if (widget.failure != null) {
      _timer?.cancel();
      _slow = false;
    }
  }

  void _wait() {
    _timer?.cancel();
    _slow = false;
    _timer = Timer(_slowOpen, () => setState(() => _slow = true));
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final failure = widget.failure;
    final choose = widget.onChoose;
    final onRetry = widget.onRetry;
    final notes = onComputer(context) ? 'your notes folder' : 'your notes';
    Widget link(String label, VoidCallback onPressed) => Pressable(
      onPressed: onPressed,
      child: Text(label, style: palette.linkWords(Font.ui)),
    );
    return ColoredBox(
      color: palette.page,
      child: Center(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 420),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                failure == null ? 'Opening your notes…' : 'Couldn’t open $notes.',
                style: TextStyle(fontSize: Font.body, color: palette.muted),
              ),
              // Its room kept from the start, so the words don't move when it shows.
              if (failure == null)
                Padding(
                  padding: const EdgeInsets.only(top: Space.md),
                  child: SizedBox.square(
                    dimension: _spinner,
                    child: _slow ? _Spinner(colour: palette.faint) : null,
                  ),
                ),
              if (failure != null) ...[
                const SizedBox(height: Space.sm),
                Semantics(
                  liveRegion: true,
                  child: Text(
                    failure,
                    textAlign: TextAlign.center,
                    style: TextStyle(fontSize: Font.ui, color: palette.error),
                  ),
                ),
                const SizedBox(height: Space.md),
                Wrap(
                  spacing: Space.md,
                  alignment: WrapAlignment.center,
                  children: [
                    link('Try again', onRetry),
                    if (choose != null) link('Choose another folder…', choose),
                  ],
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}
