// Which layout the window takes (docs/03 §5, Phone Layout): a phone or tablet under 768 px
// wide gets the bottom bar in place of the sidebar, so a narrow desktop window keeps it.
import 'dart:io';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart' show kFloatingActionButtonMargin;
import 'package:flutter/widgets.dart';

import 'kit/tokens.dart';

const phoneBreakpoint = 768.0;

// Touch targets on a phone: Android's 48 dp, iOS's 44 pt.
double get touchTarget => defaultTargetPlatform == TargetPlatform.android ? 48 : 44;

// The smallest hit area of a control on a computer (WCAG 2.5.8).
const minHitDesktop = 24.0;

bool get touchPlatform =>
    defaultTargetPlatform == TargetPlatform.android || defaultTargetPlatform == TargetPlatform.iOS;

bool isPhone(BuildContext context) =>
    touchPlatform && MediaQuery.sizeOf(context).width < phoneBreakpoint;

// Fingers, not a pointer: a phone or tablet at any width. `isPhone` picks the layout.
// Reads no MediaQuery, so a control asking rebuilds with nothing.
bool isTouch(BuildContext context) => touchPlatform;

// The smallest hit area of a control here: a finger's on a touch screen, 24 px otherwise.
double minHit(BuildContext context) => isTouch(context) ? touchTarget : minHitDesktop;

// A computer's window, whose files and local agents the app reaches; a phone's or tablet's
// vault is private to the app.
bool onComputer(BuildContext context) =>
    !isPhone(context) && !(Platform.isAndroid || Platform.isIOS);

// A view's margin at its sides: a phone keeps its narrow width for the content.
double viewSide(BuildContext context) => isPhone(context) ? Space.lg : Space.xxl;

// A full view's side margin: a share of its `room`, so the content spans any window; never
// under `least`.
double fluidSide(double room, double least) => math.max(least, room * 0.04);

// A least width or height worked out from the text: `count` ems of the interface's text at its
// size now.
double ems(BuildContext context, double count) =>
    MediaQuery.textScalerOf(context).scale(Font.ui) * count;

// Room under a scrolling view's last block, so it clears the window's foot.
const viewBottomRoom = 120.0;
// The phone's Capture button with its margins (`FloatingActionButton`'s 56).
const captureRoom = 56 + 2 * kFloatingActionButtonMargin;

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

// The room above a page's title that its header bar doesn't take: all of it on a phone, which
// has none, and nothing under a tablet's, a finger tall.
double pageTopRoom(BuildContext context) {
  if (isPhone(context)) return Space.xxl + Space.xl;
  return isTouch(context) ? 0 : Space.lg + Space.xs;
}
