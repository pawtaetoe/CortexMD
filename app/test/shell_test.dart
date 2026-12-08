// The shell end to end over an in-memory app-core.
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/shell_harness.dart';

Future<void> openPalette(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('opens a page from the sidebar with its title and body', (tester) async {
    await pumpShell(tester);
    expect(find.text('New tab'), findsWidgets);

    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();

    expect(find.text('Body of Journal.'), findsOneWidget);
    expect(find.text('Journal'), findsNWidgets(3));
  });

  testWidgets('the search box keeps the matching titles', (tester) async {
    await pumpShell(tester);
    await tester.enterText(find.widgetWithText(TextField, 'Search pages'), 'spike');
    await tester.pumpAndSettle();

    expect(find.text('Editor spike'), findsOneWidget);
    expect(find.text('Projects'), findsOneWidget);
    expect(find.text('Journal'), findsNothing);
  });

  testWidgets('the palette finds a page and Enter opens it', (tester) async {
    await pumpShell(tester);
    await openPalette(tester);
    await tester.enterText(find.byType(CommandPalette), 'reading');
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(find.byType(CommandPalette), findsNothing);
    expect(find.text('Body of Reading list.'), findsOneWidget);
  });

  testWidgets('the palette says when nothing matches, and Esc closes it', (tester) async {
    await pumpShell(tester);
    await openPalette(tester);
    await tester.enterText(find.byType(CommandPalette), 'zebra');
    await tester.pumpAndSettle();
    expect(find.text('No pages match “zebra”.'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(CommandPalette), findsNothing);
  });

  testWidgets('New page adds an Untitled page and opens it', (tester) async {
    final backend = await pumpShell(tester);
    await tester.tap(find.text('New page'));
    await tester.pumpAndSettle();

    expect(backend.created, 1);
    expect(find.text('Untitled'), findsNWidgets(3));
  });

  testWidgets('Bin and Settings open in their own tabs', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.text('Bin'));
    await tester.pumpAndSettle();
    expect(find.text('The Bin is empty. Pages you delete wait here.'), findsOneWidget);

    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();
    expect(find.textContaining('move here next'), findsOneWidget);
    // The foot button and the Bin tab, beside the Settings tab.
    expect(find.text('Bin'), findsNWidgets(2));
  });

  testWidgets('Ctrl+W closes the tab and leaves a New tab', (tester) async {
    await pumpShell(tester);
    await tester.tap(find.text('Journal'));
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyW);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();

    expect(find.text('Body of Journal.'), findsNothing);
    expect(find.text('New tab'), findsWidgets);
  });
}
