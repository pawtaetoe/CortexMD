// The app's look and letters over one widget alone, so that a sweep of its sizes meets no
// other part of the app.
import 'dart:io';

import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/kit/app_scroll.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

// The app's own letters: the test font's are far wider than any real one's.
Future<void> loadInter() async {
  final inter = FontLoader(Font.family);
  for (final face in const ['Regular', 'Medium', 'SemiBold']) {
    inter.addFont(File('fonts/Inter-$face.ttf').readAsBytes().then(ByteData.sublistView));
  }
  await inter.load();
}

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
