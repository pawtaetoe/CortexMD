// Spell checking in the editor: the wavy underline, the suggestions menu a right-click
// opens, Add to dictionary, Ignore (kept per vault), Cut, Copy and Paste, the word being
// typed, the languages' names in Settings, and how little a result rebuilds. The fake
// checker misspells "teh" and "wrod".
import 'dart:async';
import 'dart:convert';

import 'package:cortexmd/src/core/device_store.dart';
import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/editor/widgets/spell_menu.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/state/spelling.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../support/editor_harness.dart';
import '../support/fake_backend.dart';
import '../support/fake_spell.dart';
import '../support/shell_harness.dart';
import '../support/tiptap.dart';

// Long enough for a check of the lines in view to run.
Future<void> settleChecks(WidgetTester tester) async {
  await tester.pump(const Duration(milliseconds: 500));
  await tester.pump();
}

// The words line `index` draws with the wavy underline.
List<String> underlined(WidgetTester tester, EditorController editor, int index) {
  final controller = editor.handleOf(editor.idAt(index))!.controller!;
  final editable = find.byWidgetPredicate(
    (widget) => widget is EditableText && identical(widget.controller, controller),
  );
  final span = controller.buildTextSpan(context: tester.element(editable), withComposing: false);
  final words = <String>[];
  span.visitChildren((child) {
    if (child is TextSpan && child.style?.decorationStyle == TextDecorationStyle.wavy) {
      words.add(child.text ?? '');
    }
    return true;
  });
  return words;
}

// Where `word` stands in line `index`, on screen.
Offset wordAt(EditorController editor, int index, String word) {
  final handle = editor.handleOf(editor.idAt(index))!;
  final start = handle.controller!.text.indexOf(word);
  final render = handle.render!;
  final box = render
      .getBoxesForSelection(TextSelection(baseOffset: start, extentOffset: start + word.length))
      .first
      .toRect();
  return render.localToGlobal(box.center);
}

Future<void> rightClick(WidgetTester tester, Offset at) async {
  await tester.tapAt(at, buttons: kSecondaryButton, kind: PointerDeviceKind.mouse);
  await tester.pumpAndSettle();
}

void main() {
  final page = doc([
    p('I saw teh cat'),
    node('paragraph', [
      text('Run '),
      text('teh', ['code']),
      text(' now'),
    ]),
    p('all fine here'),
  ]);

  testWidgets('a misspelled word gets a wavy underline; inline code is never checked', (
    tester,
  ) async {
    final (editor, _) = await openPage(tester, page);
    await settleChecks(tester);

    expect(underlined(tester, editor, 0), ['teh']);
    expect(underlined(tester, editor, 1), isEmpty);
    expect(underlined(tester, editor, 2), isEmpty);
  });

  testWidgets('a misspelled word keeps its underline or strike with the wavy line', (tester) async {
    final (editor, _) = await openPage(
      tester,
      doc([
        node('paragraph', [
          text('teh', ['underline']),
          text(' and '),
          text('wrod', ['strike']),
          text(' plain'),
        ]),
      ]),
    );
    await settleChecks(tester);

    final controller = editor.handleOf(editor.idAt(0))!.controller!;
    final span = controller.buildTextSpan(
      context: tester.element(find.byType(EditableText).first),
      withComposing: false,
    );
    final decorations = <String, TextDecoration?>{};
    span.visitChildren((child) {
      if (child is TextSpan && child.text != null) {
        decorations[child.text!] = child.style?.decoration;
      }
      return true;
    });
    // Each word is a whole run of its own: the underline still reaches it.
    expect(underlined(tester, editor, 0), ['teh', 'wrod']);
    expect(decorations['teh'], TextDecoration.underline);
    expect(
      decorations['wrod'],
      TextDecoration.combine([TextDecoration.lineThrough, TextDecoration.underline]),
    );
    expect(decorations[' plain'], isNull);
  });

  testWidgets('a suggestion picked from the right-click menu replaces the word', (tester) async {
    final (editor, backend) = await openPage(tester, page);
    await settleChecks(tester);

    await rightClick(tester, wordAt(editor, 0, 'teh'));
    expect(find.byType(SpellMenu), findsOneWidget);
    // Under the word, not off where the page sits in the window.
    final word = wordAt(editor, 0, 'teh');
    final menu = tester.getTopLeft(find.byType(SpellMenu));
    expect(menu.dx, lessThan(word.dx));
    expect(menu.dy - word.dy, inInclusiveRange(0, 30));
    expect(find.text('the'), findsOneWidget);
    expect(find.text('ten'), findsOneWidget);
    expect(find.text('Add to dictionary'), findsOneWidget);
    expect(find.text('Ignore'), findsOneWidget);

    await tester.tap(find.text('the'));
    await tester.pumpAndSettle();

    expect(find.byType(SpellMenu), findsNothing);
    expect(editor.document[0].text, 'I saw the cat');
    await settleChecks(tester);
    expect(underlined(tester, editor, 0), isEmpty);
    expect(backend.spell.speller.added, isEmpty);
  });

  testWidgets('a right-click on a correct word opens no spelling menu', (tester) async {
    final (editor, _) = await openPage(tester, page);
    await settleChecks(tester);

    await rightClick(tester, wordAt(editor, 0, 'cat'));

    expect(find.byType(SpellMenu), findsNothing);
  });

  testWidgets('Add to dictionary takes the underline away and keeps the word', (tester) async {
    final (editor, backend) = await openPage(tester, page);
    await settleChecks(tester);

    await rightClick(tester, wordAt(editor, 0, 'teh'));
    await tester.tap(find.text('Add to dictionary'));
    await tester.pumpAndSettle();

    expect(backend.spell.speller.added, ['teh']);
    expect(underlined(tester, editor, 0), isEmpty);
    expect(editor.document[0].text, 'I saw teh cat');
  });

  testWidgets('Ignore takes the underline away and keeps the word for this vault', (tester) async {
    final (editor, backend) = await openPage(tester, page);
    await settleChecks(tester);

    await rightClick(tester, wordAt(editor, 0, 'teh'));
    await tester.tap(find.text('Ignore'));
    await tester.pumpAndSettle();

    expect(backend.spell.speller.ignored, ['teh']);
    expect(underlined(tester, editor, 0), isEmpty);
    expect(backend.device.read('spell-ignored:/vault'), ['teh']);
  });

  group('Ignore kept on the device', () {
    Future<(Spelling, FakeSpeller)> started(DeviceStore store, String root) async {
      final calls = FakeSpellCalls();
      final spelling = Spelling(calls, store);
      await spelling.start();
      spelling.loadIgnored(root);
      return (spelling, calls.speller);
    }

    test('a word ignored in a vault is ignored there after a restart', () async {
      final store = MemoryDeviceStore();
      final (first, _) = await started(store, '/vault');
      first.ignore('teh');

      final (_, speller) = await started(store, '/vault');

      expect(speller.ignored, ['teh']);
    });

    test('another vault keeps its own words', () async {
      final store = MemoryDeviceStore();
      final (first, _) = await started(store, '/vault');
      first.ignore('teh');

      final (_, speller) = await started(store, '/other');

      expect(speller.ignored, isEmpty);
    });

    test('a checker opened for another language is told the words too', () async {
      final store = MemoryDeviceStore();
      final (spelling, speller) = await started(store, '/vault');
      spelling.ignore('teh');
      speller.ignored.clear();

      spelling.setLanguage('en_GB');
      await pumpEventQueue();

      expect(speller.ignored, ['teh']);
    });

    test('a vault kept unreadable ignores nothing', () async {
      final store = MemoryDeviceStore()..write('spell-ignored:/vault', {'teh': true});

      final (_, speller) = await started(store, '/vault');

      expect(speller.ignored, isEmpty);
    });
  });

  group('Cut, Copy and Paste in the menu', () {
    Future<(EditorController, FakeClipboard)> menuOn(WidgetTester tester, String word) async {
      final clipboard = FakeClipboard(tester);
      final (editor, _) = await openPage(tester, page);
      await settleChecks(tester);
      await rightClick(tester, wordAt(editor, 0, word));
      return (editor, clipboard);
    }

    testWidgets('follow the spelling entries, with their shortcuts', (tester) async {
      await menuOn(tester, 'teh');

      final ignore = tester.getTopLeft(find.text('Ignore')).dy;
      final rows = [
        for (final label in ['Cut', 'Copy', 'Paste']) find.text(label),
      ];
      final tops = [for (final row in rows) tester.getTopLeft(row).dy];
      expect(tops, orderedEquals([...tops]..sort()));
      expect(tops.first, greaterThan(ignore));
      for (final hint in ['Ctrl+X', 'Ctrl+C', 'Ctrl+V']) {
        expect(find.text(hint), findsOneWidget);
      }
    });

    testWidgets('Copy takes the misspelled word', (tester) async {
      final (editor, clipboard) = await menuOn(tester, 'teh');

      await tester.tap(find.text('Copy'));
      await tester.pumpAndSettle();

      expect(jsonDecode(clipboard.text!), doc([p('teh')]));
      expect(editor.document[0].text, 'I saw teh cat');
    });

    testWidgets('Cut takes the word out', (tester) async {
      final (editor, clipboard) = await menuOn(tester, 'teh');

      await tester.tap(find.text('Cut'));
      await tester.pumpAndSettle();

      expect(jsonDecode(clipboard.text!), doc([p('teh')]));
      expect(editor.document[0].text, 'I saw  cat');
    });

    testWidgets('Paste puts the clipboard in place of the word', (tester) async {
      final (editor, clipboard) = await menuOn(tester, 'teh');
      clipboard.text = jsonEncode(doc([p('a')]));

      await tester.tap(find.text('Paste'));
      await tester.pumpAndSettle();

      expect(editor.document[0].text, 'I saw a cat');
    });

    testWidgets('a right-click inside a wider selection keeps it', (tester) async {
      final clipboard = FakeClipboard(tester);
      final (editor, _) = await openPage(tester, page);
      await settleChecks(tester);
      final line = editor.idAt(0);
      editor.setSelection(DocSelection(DocPosition(line, 2), DocPosition(line, 9)));
      await tester.pump();

      await rightClick(tester, wordAt(editor, 0, 'teh'));
      await tester.tap(find.text('Copy'));
      await tester.pumpAndSettle();

      expect(jsonDecode(clipboard.text!), doc([p('saw teh')]));
    });
  });

  testWidgets('Settings names each dictionary\'s language in words', (tester) async {
    await pumpShell(tester);
    tester.widget<Shell>(find.byType(Shell)).workspace.openSettings();
    await tester.pumpAndSettle();
    final picker = find.text('System (English (US))');
    await tester.scrollUntilVisible(
      picker,
      300,
      scrollable: find
          .descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable))
          .first,
    );
    await tester.pumpAndSettle();

    await tester.tap(picker);
    await tester.pumpAndSettle();

    expect(find.text('English (UK)'), findsOneWidget);
    expect(find.text('English (US)'), findsOneWidget);
  });

  group('a dictionary listing that fails', () {
    const unreadable = 'The dictionaries folder can’t be read.';
    const said = 'Couldn’t list the dictionaries. $unreadable';

    Future<void> settingsWithFailedListing(WidgetTester tester) async {
      final backend = FakeBackend()
        ..spell.languagesFailure = const BridgeError(code: 'INTERNAL', message: unreadable);
      await pumpShell(tester, backend: backend);
      tester.widget<Shell>(find.byType(Shell)).workspace.openSettings();
      await tester.pumpAndSettle();
      await tester.scrollUntilVisible(
        find.text(said),
        300,
        scrollable: find
            .descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable))
            .first,
      );
      await tester.pumpAndSettle();
    }

    testWidgets('a failed dictionary listing still shows after the checker opens', (tester) async {
      await settingsWithFailedListing(tester);

      expect(find.text(said), findsOneWidget);
      expect(find.text('System (English (US))'), findsNothing);
    });

    testWidgets('Try again lists the dictionaries', (tester) async {
      await settingsWithFailedListing(tester);

      await tester.tap(find.text('Try again'));
      await tester.pumpAndSettle();

      expect(find.text(said), findsNothing);
      expect(find.text('System (English (US))'), findsOneWidget);
    });
  });

  testWidgets('Settings picks the language from a menu that ticks the one in use', (tester) async {
    await pumpShell(tester);
    final workspace = tester.widget<Shell>(find.byType(Shell)).workspace..openSettings();
    await tester.pumpAndSettle();
    final picker = find.widgetWithText(LabelButton, 'System (English (US))');
    await tester.scrollUntilVisible(
      picker,
      300,
      scrollable: find
          .descendant(of: find.byType(SettingsView), matching: find.byType(Scrollable))
          .first,
    );
    await tester.pumpAndSettle();
    expect(find.descendant(of: picker, matching: find.byIcon(AppIcons.dropdown)), findsOneWidget);

    await tester.tap(picker);
    await tester.pumpAndSettle();
    // The system's own language is the one ticked.
    final system = find.ancestor(
      of: find.text('System (English (US))'),
      matching: find.byType(Pressable),
    );
    expect(
      find.descendant(of: system.last, matching: find.byIcon(AppIcons.chosen)),
      findsOneWidget,
    );

    await tester.tap(find.text('English (UK)'));
    await tester.pumpAndSettle();
    expect(workspace.spelling.language.value, 'en_GB');
    expect(find.widgetWithText(LabelButton, 'English (UK)'), findsOneWidget);
  });

  testWidgets('the word being typed is underlined only once the caret leaves it', (tester) async {
    final (editor, _) = await openPage(tester, doc([p('all fine'), p('next')]));
    await caret(tester, editor, 0, 8);

    await typeInto(tester, 'all fine wrod', 13);
    await settleChecks(tester);
    expect(underlined(tester, editor, 0), isEmpty);

    await typeInto(tester, 'all fine wrod ', 14);
    await settleChecks(tester);
    expect(underlined(tester, editor, 0), ['wrod']);
  });

  testWidgets('turning Check spelling off takes every underline away', (tester) async {
    final (editor, _) = await openPage(tester, page);
    await settleChecks(tester);
    tester.widget<Shell>(find.byType(Shell)).workspace.spelling.setEnabled(false);
    await tester.pump();

    expect(underlined(tester, editor, 0), isEmpty);
  });

  testWidgets('a spell result rebuilds only the line it underlines', (tester) async {
    final backend = FakeBackend();
    final gate = backend.spell.speller.gate = Completer<void>();
    final (editor, _) = await openPage(tester, page, backend: backend);
    await tester.pump(const Duration(milliseconds: 100));
    expect(underlined(tester, editor, 0), isEmpty);

    final counts = BuildCounts()..start();
    gate.complete();
    // The result lands as the first frame ends and draws in the next.
    await tester.pump();
    await tester.pump();
    counts.stop();

    expect(underlined(tester, editor, 0), ['teh']);
    expect(counts.of(EditableText), 1);
    expect(counts.of(LineRow), 0);
    expect(counts.of(PageBody), 0);
  });
}
