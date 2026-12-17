// The opening screen: a spinner once an open is slow, and when the notes can't be opened,
// plain words read out as they show, Try again, and on a computer a way to another folder.
import 'dart:async';

import 'package:cortexmd/src/ui/kit/app_progress.dart';
import 'package:cortexmd/src/core/backend.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';

// Fails to open until `opens` is set, as a notes folder on a drive that isn't there.
class _Unopenable extends FakeBackend {
  var opens = false;

  @override
  List<SpaceInfo> spaces() {
    if (!opens) throw const BridgeError(code: 'INTERNAL', message: 'The folder isn’t there.');
    return super.spaces();
  }
}

Future<_Unopenable> _pump(WidgetTester tester, Size size) async {
  tester.view
    ..physicalSize = size
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final backend = _Unopenable();
  await tester.pumpWidget(CortexMdApp(start: () async => backend));
  await tester.pumpAndSettle();
  return backend;
}

void main() {
  testWidgets('a computer says what failed and offers Try again and another folder', (
    tester,
  ) async {
    await _pump(tester, const Size(1440, 900));
    expect(find.text('Couldn’t open your notes folder.'), findsOneWidget);
    expect(find.text('The folder isn’t there.'), findsOneWidget);
    expect(find.text('Try again'), findsOneWidget);
    expect(find.text('Choose another folder…'), findsOneWidget);
    expect(find.textContaining('vault'), findsNothing);
  });

  testWidgets('Choose another folder… opens the folder switcher', (tester) async {
    await _pump(tester, const Size(1440, 900));
    await tester.tap(find.text('Choose another folder…'));
    await tester.pumpAndSettle();
    expect(find.text('Notes folders'), findsWidgets);
  });

  testWidgets('Try again opens the notes once they can be read', (tester) async {
    final backend = await _pump(tester, const Size(1440, 900));
    backend.opens = true;
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(find.byType(Shell), findsOneWidget);
    expect(find.text('Couldn’t open your notes folder.'), findsNothing);
  });

  testWidgets('a phone has no folders to choose, only Try again', (tester) async {
    await _pump(tester, const Size(390, 844));
    expect(find.text('Couldn’t open your notes.'), findsOneWidget);
    expect(find.text('Try again'), findsOneWidget);
    expect(find.text('Choose another folder…'), findsNothing);
  });

  testWidgets('while it opens it says so without the word vault', (tester) async {
    tester.view
      ..physicalSize = const Size(1440, 900)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(CortexMdApp(start: () => Completer<Backend>().future));
    await tester.pump();
    expect(find.text('Opening your notes…'), findsOneWidget);
  });

  testWidgets('a spinner shows only once an open has taken 400 ms', (tester) async {
    tester.view
      ..physicalSize = const Size(1440, 900)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(CortexMdApp(start: () => Completer<Backend>().future));
    final words = tester.getCenter(find.text('Opening your notes…'));

    await tester.pump(const Duration(milliseconds: 399));
    expect(find.byType(AppProgress), findsNothing);
    await tester.pump(const Duration(milliseconds: 1));
    expect(find.byType(AppProgress), findsOneWidget);
    // Its room was there from the start.
    expect(tester.getCenter(find.text('Opening your notes…')), words);
  });

  testWidgets('a quick open never shows the spinner', (tester) async {
    tester.view
      ..physicalSize = const Size(1440, 900)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(CortexMdApp(start: () async => FakeBackend()));
    for (var waited = 0; waited < 400; waited += 50) {
      expect(find.byType(AppProgress), findsNothing);
      await tester.pump(const Duration(milliseconds: 50));
    }
    await tester.pumpAndSettle();
    expect(find.byType(Shell), findsOneWidget);
  });

  testWidgets('what failed is read out when it shows', (tester) async {
    final semantics = tester.ensureSemantics();
    await _pump(tester, const Size(1440, 900));
    expect(
      tester.getSemantics(find.text('The folder isn’t there.')),
      isSemantics(isLiveRegion: true),
    );
    semantics.dispose();
  });
}
