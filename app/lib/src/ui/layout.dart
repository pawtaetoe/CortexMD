// Which layout the window takes (docs/03 §5, Phone Layout): a phone or tablet under 768 px
// wide gets the bottom bar in place of the sidebar, so a narrow desktop window keeps it.
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import 'tokens.dart';

const phoneBreakpoint = 768.0;

// Touch targets on a phone (Material's 48 dp less a little, as the React app's 44 px).
const touchTarget = 44.0;

bool get touchPlatform =>
    defaultTargetPlatform == TargetPlatform.android || defaultTargetPlatform == TargetPlatform.iOS;

bool isPhone(BuildContext context) =>
    touchPlatform && MediaQuery.sizeOf(context).width < phoneBreakpoint;

// A computer's window, whose files and local agents the app reaches; a phone's or tablet's
// vault is private to the app.
bool onComputer(BuildContext context) =>
    !isPhone(context) && !(Platform.isAndroid || Platform.isIOS);

// A view's margin at its sides: a phone keeps its narrow width for the content.
double viewSide(BuildContext context) => isPhone(context) ? Space.lg : Space.xxl;

// The notes' width chosen in Settings or a page's ⋯ menu (docs/03 §4, Note Width), for the
// page below; Medium where none is given.
class NoteWidth extends InheritedWidget {
  const NoteWidth({super.key, required this.width, required super.child});

  final double width;

  static double of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<NoteWidth>()?.width ?? Space.noteWidth;

  @override
  bool updateShouldNotify(NoteWidth old) => old.width != width;
}
