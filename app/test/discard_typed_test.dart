// Closing a panel or a sheet with typed words asks first, however it is closed and also while
// it saves; with nothing typed, or once it has saved, it just closes.
import 'dart:async';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/state/notices.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/settings/settings_parts.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

const _question = 'Discard what you typed?';

class _Form extends StatefulWidget {
  const _Form(this.save);

  final Future<void> Function() save;

  @override
  State<_Form> createState() => _FormState();
}

class _FormState extends State<_Form> with RunsBusy {
  final _title = TextEditingController(text: 'Before');

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => PanelCard(
    label: 'Form',
    child: Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        const PanelHeading('Form'),
        SettingsField(controller: _title, label: 'Title'),
        if (failure != null) Text(failure!),
        PanelFooter(
          action: 'Save',
          busy: busy,
          onAction: () => runInPanel(Notices(), widget.save, doing: 'save it'),
        ),
      ],
    ),
  );
}

final _form = find.text('Form');

Future<void> _open(WidgetTester tester, {Future<void> Function()? save, bool sheet = false}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Builder(
        builder: (context) => TextButton(
          onPressed: () {
            final show = sheet ? showSheet<void> : showPanel<void>;
            show(context, (_) => _Form(save ?? () async {}));
          },
          child: const Text('Open'),
        ),
      ),
    ),
  );
  await tester.tap(find.text('Open'));
  await tester.pumpAndSettle();
  expect(_form, findsOneWidget);
}

final Map<String, Future<void> Function(WidgetTester tester)> _closes = {
  'Escape': (tester) => tester.sendKeyEvent(LogicalKeyboardKey.escape),
  'a click outside': (tester) => tester.tapAt(const Offset(4, 4)),
  'Back': (tester) => tester.binding.handlePopRoute(),
  'the close button': (tester) => tester.tap(find.byIcon(AppIcons.close)),
  'Cancel': (tester) => tester.tap(find.text('Cancel')),
};

void main() {
  for (final MapEntry(key: how, value: close) in _closes.entries) {
    testWidgets('$how asks before typed words are lost', (tester) async {
      await _open(tester);
      await tester.enterText(find.byType(TextField), 'After');
      await close(tester);
      await tester.pumpAndSettle();
      expect(find.text(_question), findsOneWidget);

      await tester.tap(find.text('Keep editing'));
      await tester.pumpAndSettle();
      expect(find.text(_question), findsNothing);
      expect(find.text('After'), findsOneWidget);

      await close(tester);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Discard'));
      await tester.pumpAndSettle();
      expect(_form, findsNothing);
      expect(find.text('Open'), findsOneWidget);
    });

    testWidgets('$how closes at once with nothing typed', (tester) async {
      await _open(tester);
      await close(tester);
      await tester.pumpAndSettle();
      expect(find.text(_question), findsNothing);
      expect(_form, findsNothing);
      expect(find.text('Open'), findsOneWidget);
    });
  }

  testWidgets('the question stands in for the dialog and dims the window no further', (
    tester,
  ) async {
    double shown() => tester
        .widget<FadeTransition>(
          find.ancestor(of: _form, matching: find.byType(FadeTransition)).first,
        )
        .opacity
        .value;
    // The barriers that paint: the page's own and a popup's clear one don't.
    int dimmed() => tester
        .widgetList<AnimatedModalBarrier>(find.byType(AnimatedModalBarrier))
        .where((barrier) => (barrier.color.value?.a ?? 0) > 0)
        .length;

    await _open(tester);
    await tester.enterText(find.byType(TextField), 'After');
    expect((shown(), dimmed()), (1, 1));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text(_question), findsOneWidget);
    expect((shown(), dimmed()), (0, 1));

    await tester.tap(find.text('Keep editing'));
    await tester.pumpAndSettle();
    expect((shown(), dimmed()), (1, 1));

    // Discarded, it doesn't show again on its way out.
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 40));
    expect(shown(), 0);
    await tester.pumpAndSettle();
    expect(_form, findsNothing);
  });

  for (final words in ['', '  ', 'Before']) {
    testWidgets('words left as "$words" are not asked about', (tester) async {
      await _open(tester);
      await tester.enterText(find.byType(TextField), 'After');
      await tester.enterText(find.byType(TextField), words);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.text(_question), findsNothing);
      expect(_form, findsNothing);
    });
  }

  testWidgets('a save that works closes the panel without asking', (tester) async {
    await _open(tester);
    await tester.enterText(find.byType(TextField), 'After');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.text(_question), findsNothing);
    expect(_form, findsNothing);
    expect(find.text('Open'), findsOneWidget);
  });

  testWidgets('asked while it saves, a save that works closes both', (tester) async {
    final saving = Completer<void>();
    await _open(tester, save: () => saving.future);
    await tester.enterText(find.byType(TextField), 'After');
    await tester.tap(find.text('Save'));
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump(const Duration(seconds: 1));
    expect(find.text(_question), findsOneWidget);

    saving.complete();
    await tester.pumpAndSettle();
    expect(find.text(_question), findsNothing);
    expect(_form, findsNothing);
    expect(find.text('Open'), findsOneWidget);
  });

  testWidgets('asked while it saves, a refused save keeps the words', (tester) async {
    final saving = Completer<void>();
    await _open(tester, save: () => saving.future);
    await tester.enterText(find.byType(TextField), 'After');
    await tester.tap(find.text('Save'));
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump(const Duration(seconds: 1));

    saving.completeError(const BridgeError(code: 'IO', message: 'It was refused.'));
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.text('Keep editing'));
    await tester.pumpAndSettle();
    expect(find.text('After'), findsOneWidget);
    expect(find.textContaining('Couldn’t save it.'), findsOneWidget);
  });

  testWidgets('a sheet dragged down with typed words rises again and asks', (tester) async {
    await _open(tester, sheet: true);
    await tester.enterText(find.byType(TextField), 'After');
    await tester.fling(_form, const Offset(0, 400), 2000);
    await tester.pumpAndSettle();
    expect(find.text(_question), findsOneWidget);
    await tester.tap(find.text('Keep editing'));
    await tester.pumpAndSettle();
    expect(find.text('After'), findsOneWidget);

    await tester.fling(_form, const Offset(0, 400), 2000);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard'));
    await tester.pumpAndSettle();
    expect(_form, findsNothing);
    expect(find.text('Open'), findsOneWidget);
  });

  testWidgets('a sheet dragged down with nothing typed closes', (tester) async {
    await _open(tester, sheet: true);
    await tester.fling(_form, const Offset(0, 400), 2000);
    await tester.pumpAndSettle();
    expect(_form, findsNothing);
  });
}
