// Templates (React's templateCommands and TemplateDialog): the palette offers "New from
// template" for each page under the root templates/ folder, and a dialog names the new page.
import 'package:cortexmd/src/ui/page/template_dialog.dart';
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

FakeBackend _withTemplates({bool paired = false}) {
  final backend = FakeBackend(paired: paired);
  backend.pages['local']!
    ..['Templates/Meeting.md'] = 'Meeting'
    ..['templates/Daily.md'] = 'Daily'
    // Not under the root folder, so not a template.
    ..['Projects/templates/Old.md'] = 'Old';
  return backend;
}

Future<void> _palette(WidgetTester tester, String query) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pumpAndSettle();
  await tester.enterText(find.byType(CommandPalette), query);
  await tester.pumpAndSettle();
}

Finder _commands() => find.textContaining('New from template: ');

void main() {
  testWidgets('the palette offers each template by title, with what it does', (tester) async {
    await pumpShell(tester, backend: _withTemplates());
    await _palette(tester, 'template');

    final labels = [
      for (final text in tester.widgetList<Text>(_commands())) text.textSpan!.toPlainText(),
    ];
    expect(labels, ['New from template: Daily', 'New from template: Meeting']);
    expect(find.text('A new page from this template, its placeholders filled'), findsNWidgets(2));
  });

  testWidgets('while a server is open, each names its side', (tester) async {
    await pumpShell(tester, backend: _withTemplates(paired: true));
    await _palette(tester, 'meeting');
    expect(find.text('A new page from this template, in This device'), findsOneWidget);
  });

  testWidgets('a read-only vault offers none', (tester) async {
    await pumpShell(tester, backend: _withTemplates()..readOnly = true);
    await _palette(tester, 'template');
    expect(_commands(), findsNothing);
  });

  testWidgets('the dialog names the page, makes it and opens it', (tester) async {
    final backend = _withTemplates();
    await pumpShell(tester, backend: backend);
    await _palette(tester, 'meeting');
    await tester.tap(find.text('New from template: Meeting'));
    await tester.pumpAndSettle();

    expect(find.text('New from “Meeting”'), findsOneWidget);
    expect(
      find.text('The page’s title, today’s date and the time fill in where the template asks.'),
      findsOneWidget,
    );
    await tester.enterText(find.widgetWithText(TextField, 'Untitled'), 'Standup');
    await tester.tap(find.text('Create page'));
    await tester.pumpAndSettle();

    expect(backend.fromTemplates, [('Templates/Meeting.md', 'Standup')]);
    expect(find.byType(TemplateDialog), findsNothing);
    expect(find.text('Body of Standup.'), findsOneWidget);
  });

  testWidgets('a failure shows in its slot and keeps the title typed', (tester) async {
    await pumpShell(tester, backend: _withTemplates());
    await _palette(tester, 'daily');
    await tester.tap(find.text('New from template: Daily'));
    await tester.pumpAndSettle();
    final create = tester.getTopLeft(find.text('Create page'));

    await tester.enterText(find.byType(TextField).last, 'fail');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();

    expect(find.text('The server is unreachable.'), findsOneWidget);
    expect(find.text('fail'), findsOneWidget);
    // The buttons stay where they were.
    expect(tester.getTopLeft(find.text('Create page')), create);
  });

  testWidgets('at double text size a failure of two lines is shown whole', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await pumpShell(tester, backend: _withTemplates());
    shellWorkspace(tester).nameFromTemplate!('templates/Daily.md', 'Daily');
    await tester.pumpAndSettle();
    final create = tester.getTopLeft(find.text('Create page'));

    await tester.enterText(find.byType(TextField).last, 'fail');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();

    // The slot grew with the text instead of cutting it, and the buttons wrapped, not overflowed.
    expect(tester.takeException(), isNull);
    final failure = tester.renderObject<RenderParagraph>(find.text('The server is unreachable.'));
    expect(failure.didExceedMaxLines, isFalse);
    expect(tester.getTopLeft(find.text('Create page')).dy, greaterThanOrEqualTo(create.dy));
  });

  testWidgets('on a phone sideways a refusal and Create show over the keyboard', (tester) async {
    await pumpShell(tester, backend: _withTemplates(), size: const Size(740, 360));
    shellWorkspace(tester).nameFromTemplate!('templates/Daily.md', 'Daily');
    tester.view.viewInsets = const FakeViewPadding(bottom: 180);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, 'fail');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();

    final reason = tester.getRect(find.text('The server is unreachable.'));
    expect(reason.top, greaterThanOrEqualTo(0));
    expect(reason.bottom, lessThanOrEqualTo(180));
    await tester.ensureVisible(find.text('Create page'));
    await tester.pumpAndSettle();
    expect(find.text('Create page').hitTestable(), findsOneWidget);
  });

  testWidgets('on a phone it rises as a sheet from the bottom', (tester) async {
    await pumpShell(tester, backend: _withTemplates(), size: const Size(390, 844));
    final workspace = shellWorkspace(tester);
    workspace.nameFromTemplate!('Templates/Meeting.md', 'Meeting');
    await tester.pumpAndSettle();

    expect(find.byType(BottomSheet), findsOneWidget);
    expect(find.text('New from “Meeting”'), findsOneWidget);
    expect(tester.getBottomLeft(find.byType(BottomSheet)).dy, 844);
  });
}
