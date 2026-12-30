// The app's look and letters over one widget alone, so that a sweep of its sizes meets no
// other part of the app.
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/kit/app_scroll.dart';
import 'package:flutter/material.dart';

export 'app_fonts.dart';

// Shows `child`, else an empty page to open a dialog over; takes its workspace down as it goes.
class BareHost extends StatefulWidget {
  const BareHost({super.key, required this.workspace, this.child = const Placeholder()});

  final Workspace workspace;
  final Widget child;

  @override
  State<BareHost> createState() => _BareHostState();
}

class _BareHostState extends State<BareHost> {
  @override
  void dispose() {
    widget.workspace.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
    scrollBehavior: const AppScrollBehavior(),
    builder: (context, child) => Themed(theme: widget.workspace.appearance.theme, child: child!),
    home: Material(child: widget.child),
  );
}
