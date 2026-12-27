// The property bar and the page's art (the React app's PropertyBar, PageIcon, IconPicker and
// PageCover): status from a menu, tags as chips, dates and times in pickers, an icon and a
// cover above the title, each kept in the frontmatter as React keeps it.
import 'dart:convert';

import 'package:cortexmd/src/core/pick_cover.dart';
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/folder/property_types.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/ui/kit/app_date_picker.dart';
import 'package:cortexmd/src/ui/kit/app_time_picker.dart';
import 'package:cortexmd/src/ui/page/page_art.dart';
import 'package:cortexmd/src/ui/page/property_bar.dart';
import 'package:cortexmd/src/ui/page/property_fields.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/tiptap.dart';

Future<FakeBackend> _openJournal(WidgetTester tester, Map<String, Object?> properties) async {
  final backend = FakeBackend()..properties['Journal.md'] = properties;
  await pumpShell(tester, backend: backend);
  await tester.tap(find.descendant(of: find.byType(RowBody), matching: find.text('Journal')));
  await tester.pumpAndSettle();
  return backend;
}

// The frontmatter last saved, as its properties.
Map<String, Object?> _saved(FakeBackend backend) {
  final saved = backend.savedFrontmatter.last;
  return (jsonDecode(saved.substring(4, saved.length - 5)) as Map).cast<String, Object?>();
}

Future<void> _settle(WidgetTester tester) async {
  await tester.pump(const Duration(seconds: 2));
  await tester.pumpAndSettle();
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

const _native = 'Projects/Native app.md';
const _phone = Size(390, 844);
const _desk = Size(1440, 900);

// Native app open at `size`, tagged and estimated at 1 by its parent's Estimate, a number,
// with `lines` paragraphs.
Future<FakeBackend> _openNative(WidgetTester tester, {Size size = _desk, int lines = 1}) async {
  final backend = FakeBackend()
    ..properties[_native] = {
      'tags': ['ui'],
      'Estimate': 1,
    }
    ..bodies[_native] = jsonEncode(doc([for (var line = 0; line < lines; line++) p('Line $line')]))
    ..propertyDefs['Projects.md'] = [definition('Estimate', PropertyType.number)];
  await pumpShell(tester, backend: backend, size: size);
  await shellWorkspace(tester).openPage('Journal.md', 'Journal');
  await tester.pumpAndSettle();
  await shellWorkspace(tester).openPage(_native, 'Native app');
  await tester.pumpAndSettle();
  return backend;
}

Future<void> _openOther(WidgetTester tester) async {
  await shellWorkspace(tester).openPage('Reading list.md', 'Reading list');
  await _settle(tester);
}

// The field of the property `label`.
Finder _typed(String label) => find.descendant(
  of: find.byWidgetPredicate((widget) => widget is TypedField && widget.label == label),
  matching: find.byType(TextField),
);

void main() {
  group('status', () {
    testWidgets('shows as a chip and changes from a menu of the five statuses', (tester) async {
      final backend = await _openJournal(tester, {'status': 'review'});
      expect(find.widgetWithText(StatusChip, 'Review'), findsOneWidget);

      await _tap(tester, find.bySemanticsLabel(RegExp('^Status: Review')));
      for (final label in ['Active', 'Review', 'Backlog', 'Done', 'Archived']) {
        expect(find.text(label), findsWidgets, reason: label);
      }
      await _tap(tester, find.text('Done').last);
      await _settle(tester);

      expect(_saved(backend)['status'], 'done');
      expect(find.widgetWithText(StatusChip, 'Done'), findsOneWidget);
    });

    testWidgets('a status of its own shows as it is', (tester) async {
      await _openJournal(tester, {'status': 'draft'});
      expect(find.widgetWithText(StatusChip, 'draft'), findsOneWidget);
    });

    // Each status's tone, in light and dark: active blue, review amber, done green, the rest
    // (archived, backlog and a status of its own) neutral.
    for (final dark in [false, true]) {
      testWidgets('statuses take their tones from the palette in ${dark ? 'dark' : 'light'}', (
        tester,
      ) async {
        tester.platformDispatcher.platformBrightnessTestValue = dark
            ? Brightness.dark
            : Brightness.light;
        addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
        final tones = (dark ? Palette.dark : Palette.light).tones;
        for (final (status, tone) in [
          ('active', tones.blue),
          ('review', tones.amber),
          ('done', tones.green),
          ('archived', tones.neutral),
          ('backlog', tones.neutral),
          ('draft', tones.neutral),
        ]) {
          await tester.pumpWidget(
            MaterialApp(
              home: Scaffold(
                body: StatusChip(status: status, label: status),
              ),
            ),
          );
          final fill =
              tester
                      .widget<Container>(
                        find
                            .descendant(
                              of: find.byType(StatusChip),
                              matching: find.byType(Container),
                            )
                            .first,
                      )
                      .decoration!
                  as BoxDecoration;
          expect(fill.color, tone.fill, reason: status);
          expect(tester.widget<Text>(find.text(status)).style!.color, tone.ink, reason: status);
        }
      });
    }
  });

  testWidgets('at double text size a property name wraps to a second line, whole', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await _openJournal(tester, {
      'date': '2026-12-09',
      'end': '2026-12-10',
      'time': '09:30',
      'end_time': '10:30',
    });

    expect(tester.takeException(), isNull);
    final label = find.text('End time');
    expect(label, findsOneWidget);
    final paragraph = tester.renderObject<RenderParagraph>(label);
    expect(paragraph.didExceedMaxLines, isFalse);
    // Wrapped, the label is taller than one line, and its row is at least the field's height.
    expect(paragraph.size.height, greaterThan(32));
  });

  group('tags', () {
    testWidgets('show as chips; one is removed, typed, or taken off with Backspace', (
      tester,
    ) async {
      final backend = await _openJournal(tester, {
        'tags': ['work', 'home'],
      });
      expect(find.widgetWithText(TagChip, 'work'), findsOneWidget);

      await _tap(tester, find.bySemanticsLabel('Remove tag work'));
      await tester.enterText(find.widgetWithText(TextField, 'Add tag'), 'idea');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await _settle(tester);
      expect(_saved(backend)['tags'], ['home', 'idea']);

      await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
      await _settle(tester);
      expect(_saved(backend)['tags'], ['home']);
    });

    testWidgets('the last tag taken off removes the key', (tester) async {
      final backend = await _openJournal(tester, {
        'tags': ['work'],
      });
      await _tap(tester, find.bySemanticsLabel('Remove tag work'));
      await _settle(tester);
      expect(_saved(backend).containsKey('tags'), isFalse);
      // The row stays to type in, until it is removed.
      expect(find.widgetWithText(TextField, 'Empty'), findsOneWidget);
    });
  });

  group('dates and times', () {
    testWidgets('a date is picked in the date picker', (tester) async {
      final backend = await _openJournal(tester, {'date': '2026-12-09'});
      expect(find.text('Dec 9, 2026'), findsOneWidget);

      await _tap(tester, find.bySemanticsLabel(RegExp('^Date: ')));
      expect(find.byType(AppDatePicker), findsOneWidget);
      // A tap on the day picks it; there is no OK.
      await _tap(tester, find.text('12'));
      await _settle(tester);
      expect(_saved(backend)['date'], '2026-12-12');
    });

    testWidgets('a time is picked in the time picker', (tester) async {
      final backend = await _openJournal(tester, {'date': '2026-12-09', 'time': '09:30'});
      expect(find.text('9:30 AM'), findsOneWidget);
      await _tap(tester, find.bySemanticsLabel(RegExp('^Time: ')));
      expect(find.byType(AppTimePicker), findsOneWidget);
      await _tap(tester, find.text('10:30 AM'));
      await _settle(tester);
      expect(_saved(backend)['time'], '10:30');
    });

    testWidgets('a value the Calendar can’t read says so in words', (tester) async {
      await _openJournal(tester, {'date': 'soon'});
      expect(find.text('“soon” isn’t a date, so the Calendar skips it.'), findsOneWidget);
    });

    testWidgets('an end before the start says the Calendar skips it', (tester) async {
      await _openJournal(tester, {
        'date': '2026-12-09',
        'end': '2026-12-01',
        'time': '10:00',
        'end_time': '09:00',
      });
      expect(find.text('Before the start, so the Calendar skips it.'), findsOneWidget);
      expect(find.text('Not after the start, so the Calendar skips it.'), findsOneWidget);
    });

    testWidgets('a one-digit hour reads, and an end at 10:00 is after a 9:30 start', (
      tester,
    ) async {
      await _openJournal(tester, {'date': '2026-12-09', 'time': '9:30', 'end_time': '10:00'});
      expect(find.text('9:30 AM'), findsOneWidget);
      expect(find.text('10:00 AM'), findsOneWidget);
      expect(find.textContaining('the Calendar skips it'), findsNothing);
    });

    testWidgets('an end at 9:30 is not after a 10:00 start', (tester) async {
      await _openJournal(tester, {'date': '2026-12-09', 'time': '10:00', 'end_time': '9:30'});
      expect(find.text('Not after the start, so the Calendar skips it.'), findsOneWidget);
    });

    testWidgets('End date and Time are offered only once there is a date', (tester) async {
      await _openJournal(tester, {});
      await _tap(tester, find.text('Add a property'));
      expect(find.text('Date'), findsOneWidget);
      expect(find.text('End date'), findsNothing);
      expect(find.text('Time'), findsNothing);
    });
  });

  group('typed fields', () {
    testWidgets('a number problem clears once the saved value is typed back', (tester) async {
      final problems = <String?>[];
      await tester.pumpWidget(
        MaterialApp(
          home: Material(
            child: TypedField(
              label: 'Effort',
              value: '5',
              type: PropertyType.number,
              onChanged: (_) {},
              onProblem: problems.add,
            ),
          ),
        ),
      );

      await tester.enterText(find.byType(TextField), 'abc');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pump();
      expect(problems.last, '“abc” isn’t a number.');

      await tester.enterText(find.byType(TextField), '5');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pump();
      expect(problems.last, isNull);
    });
  });

  group('left with a value still in its field', () {
    for (final (how, size, leave) in [
      (
        'Back on a phone',
        _phone,
        (WidgetTester tester) async {
          await tester.binding.handlePopRoute();
          await _settle(tester);
          expect(shellWorkspace(tester).tabs.currentPath.value, 'Journal.md');
        },
      ),
      ('another page on a computer', _desk, _openOther),
    ]) {
      testWidgets('$how keeps the number', (tester) async {
        final backend = await _openNative(tester, size: size);
        await tester.enterText(_typed('Estimate'), '42');
        await leave(tester);
        expect(tester.takeException(), isNull);
        expect(_saved(backend)['Estimate'], 42);
        expect(_saved(backend)['tags'], ['ui']);
      });

      testWidgets('$how keeps the tag', (tester) async {
        final backend = await _openNative(tester, size: size);
        await tester.enterText(find.widgetWithText(TextField, 'Add tag'), 'idea');
        await leave(tester);
        expect(tester.takeException(), isNull);
        expect(_saved(backend)['tags'], ['ui', 'idea']);
      });
    }

    testWidgets('an emptied value is taken out', (tester) async {
      final backend = await _openNative(tester);
      await tester.enterText(_typed('Estimate'), '');
      await _openOther(tester);
      expect(_saved(backend).containsKey('Estimate'), isFalse);
    });

    testWidgets('text that isn’t a number says so, and the value stays', (tester) async {
      final backend = await _openNative(tester);
      await tester.enterText(_typed('Estimate'), '4x');
      await _openOther(tester);
      expect(tester.takeException(), isNull);
      expect(find.text('Couldn’t change Estimate. “4x” isn’t a number.'), findsOneWidget);
      expect(backend.saveTries, isEmpty);
    });

    testWidgets('a refused value says why', (tester) async {
      final backend = await _openNative(tester);
      await tester.enterText(_typed('Estimate'), '42');
      backend.propertyRefusal = 'This page’s details can’t be read.';
      await _openOther(tester);
      expect(
        find.text('Couldn’t change Estimate. This page’s details can’t be read.'),
        findsOneWidget,
      );
      expect(backend.saveTries, isEmpty);
    });

    // Written another way, 1 is still the number saved.
    for (final same in ['1', ' 1 ', '1.0']) {
      testWidgets('“$same” over 1 saves nothing', (tester) async {
        final backend = await _openNative(tester);
        await tester.enterText(_typed('Estimate'), same);
        await _openOther(tester);
        expect(backend.saveTries, isEmpty);
      });
    }

    testWidgets('a save that fails keeps the value for the page to open on', (tester) async {
      final backend = await _openNative(tester);
      backend.saveFails = const BridgeError(code: 'IO', message: 'The disk is full.');
      await tester.enterText(_typed('Estimate'), '42');
      await _openOther(tester);
      expect(find.textContaining('Couldn’t save “Native app”.'), findsOneWidget);

      backend.saveFails = null;
      await shellWorkspace(tester).openPage(_native, 'Native app');
      await _settle(tester);
      expect(tester.widget<TextField>(_typed('Estimate')).controller!.text, '42');
      expect(_saved(backend)['Estimate'], 42);
    });

    testWidgets('a window made as narrow as a phone keeps it', (tester) async {
      final backend = await _openNative(tester);
      await tester.enterText(_typed('Estimate'), '42');
      tester.view.physicalSize = _phone;
      await _settle(tester);
      expect(tester.takeException(), isNull);
      expect(_saved(backend)['Estimate'], 42);
    });

    testWidgets('a page deleted elsewhere puts it in the copy', (tester) async {
      final backend = await _openNative(tester);
      await tester.enterText(_typed('Estimate'), '42');
      backend.pages['local']!.remove(_native);
      await _openOther(tester);
      expect(backend.saveTries, [(_native, 'rev-0')]);
      expect(find.textContaining('What you typed was kept as a copy.'), findsOneWidget);
    });

    testWidgets('removing the property doesn’t bring it back', (tester) async {
      final backend = await _openNative(tester, size: _phone);
      await tester.enterText(_typed('Estimate'), '42');
      await _tap(tester, find.bySemanticsLabel('Remove Estimate'));
      expect(_typed('Estimate'), findsNothing);
      await _settle(tester);
      await _openOther(tester);
      expect(tester.takeException(), isNull);
      expect(_saved(backend).containsKey('Estimate'), isFalse);
    });

    testWidgets('a hidden app saves it, and the field stays open', (tester) async {
      final backend = await _openNative(tester, size: _phone);
      await tester.enterText(_typed('Estimate'), '42');
      addTearDown(
        () => tester.binding
          ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
          ..handleAppLifecycleStateChanged(AppLifecycleState.resumed),
      );
      tester.binding
        ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
        ..handleAppLifecycleStateChanged(AppLifecycleState.hidden);
      await tester.idle();
      expect(_saved(backend)['Estimate'], 42);
      expect(tester.widget<TextField>(_typed('Estimate')).focusNode!.hasFocus, isTrue);
    });

    testWidgets('the header scrolled away and back loses nothing', (tester) async {
      final backend = await _openNative(tester, lines: 200);
      await tester.enterText(_typed('Estimate'), '01');
      FocusManager.instance.primaryFocus!.unfocus();
      await tester.pumpAndSettle();
      final page = find.byType(EditorView);
      await tester.drag(page, const Offset(0, -4000));
      await tester.pumpAndSettle();
      expect(find.byType(PropertyBar), findsNothing);
      await tester.drag(page, const Offset(0, 8000));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(find.byType(PropertyBar), findsOneWidget);
      expect(backend.saveTries, isEmpty);
    });
  });

  // The page as another app left it, with Estimate at 5.
  Future<void> changedElsewhere(WidgetTester tester, FakeBackend backend) async {
    backend
      ..properties[_native]!['Estimate'] = 5
      ..revs[_native] = 'rev-elsewhere'
      ..eventSink.add(AppEvent(name: 'vault-changed', payload: jsonEncode([_native])));
    await _settle(tester);
  }

  testWidgets('a value changed elsewhere shows in a field pressed but not typed in', (
    tester,
  ) async {
    final backend = await _openNative(tester);
    await _tap(tester, _typed('Estimate'));
    await changedElsewhere(tester, backend);
    expect(tester.widget<TextField>(_typed('Estimate')).controller!.text, '5');
    await _openOther(tester);
    expect(backend.saveTries, isEmpty);
  });

  testWidgets('a value changed elsewhere leaves what is being typed', (tester) async {
    final backend = await _openNative(tester);
    await tester.enterText(_typed('Estimate'), '42');
    await changedElsewhere(tester, backend);
    expect(tester.widget<TextField>(_typed('Estimate')).controller!.text, '42');
  });

  group('adding and removing', () {
    testWidgets('Add a property, Date opens the date picker at once', (tester) async {
      final backend = await _openJournal(tester, {});
      await _tap(tester, find.text('Add a property'));
      await _tap(tester, find.text('Date'));
      expect(find.byType(AppDatePicker), findsOneWidget);
      await _tap(tester, find.text('12'));
      await _settle(tester);
      expect(_saved(backend)['date'], matches(RegExp(r'^\d{4}-\d{2}-12$')));
    });

    testWidgets('Add a property, Status opens its choices at once', (tester) async {
      final backend = await _openJournal(tester, {});
      await _tap(tester, find.text('Add a property'));
      await _tap(tester, find.text('Status'));
      for (final label in ['Active', 'Review', 'Backlog', 'Done', 'Archived']) {
        expect(find.text(label), findsWidgets, reason: label);
      }
      await _tap(tester, find.text('Done').last);
      await _settle(tester);
      expect(_saved(backend)['status'], 'done');
    });

    testWidgets('Add a property, Tags puts the cursor in the tag field', (tester) async {
      await _openJournal(tester, {});
      await _tap(tester, find.text('Add a property'));
      await _tap(tester, find.text('Tags'));
      final field = tester.widget<TextField>(find.widgetWithText(TextField, 'Empty'));
      expect(field.focusNode!.hasFocus, isTrue);
    });

    testWidgets('removing a property says so, and Undo puts its value back', (tester) async {
      final backend = await _openJournal(tester, {'status': 'review', 'date': '2026-12-09'});
      await _tap(tester, find.bySemanticsLabel('Remove Status'));
      await _settle(tester);
      expect(_saved(backend).containsKey('status'), isFalse);
      expect(find.text('Removed Status.'), findsOneWidget);
      expect(find.text('Undo'), findsOneWidget);

      await _tap(tester, find.text('Undo'));
      await _settle(tester);
      expect(_saved(backend)['status'], 'review');
      expect(_saved(backend)['date'], '2026-12-09');
      expect(find.widgetWithText(StatusChip, 'Review'), findsOneWidget);
      expect(find.text('Removed Status.'), findsNothing);
    });

    testWidgets('Undo after leaving the page still puts the value back in its file', (
      tester,
    ) async {
      final backend = await _openJournal(tester, {'status': 'review'});
      await _tap(tester, find.bySemanticsLabel('Remove Status'));
      await _settle(tester);
      expect(_saved(backend).containsKey('status'), isFalse);

      await tester.tap(
        find.descendant(of: find.byType(RowBody), matching: find.text('Reading list')),
      );
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Undo'));
      await _settle(tester);

      final (path, edits) = backend.propertyEdits.single;
      expect(path, 'Journal.md');
      expect([for (final edit in edits) (edit.key, edit.valueJson)], [('status', '"review"')]);
    });

    testWidgets('removing a property still being filled in has nothing to undo', (tester) async {
      await _openJournal(tester, {});
      await _tap(tester, find.text('Add a property'));
      await _tap(tester, find.text('Tags'));
      await _tap(tester, find.bySemanticsLabel('Remove Tags'));
      expect(find.text('Undo'), findsNothing);
      expect(find.text('Removed Tags.'), findsNothing);
    });
  });

  group('icon and cover', () {
    testWidgets('Add icon picks an emoji, kept as the icon property, and it can go', (
      tester,
    ) async {
      final backend = await _openJournal(tester, {});
      await _tap(tester, find.text('Add icon'));
      expect(find.byType(IconPicker), findsOneWidget);
      await _tap(tester, find.text('🚀'));
      await _settle(tester);
      expect(_saved(backend)['icon'], '🚀');

      await _tap(tester, find.bySemanticsLabel('Change icon'));
      await _tap(tester, find.text('Remove icon'));
      await _settle(tester);
      expect(_saved(backend).containsKey('icon'), isFalse);
      expect(find.text('Add icon'), findsOneWidget);
    });

    testWidgets('any emoji can be typed in', (tester) async {
      final backend = await _openJournal(tester, {});
      await _tap(tester, find.text('Add icon'));
      await tester.enterText(find.widgetWithText(TextField, 'Any emoji'), '🦊');
      await _tap(tester, find.text('Use'));
      await _settle(tester);
      expect(_saved(backend)['icon'], '🦊');
    });

    testWidgets('Add cover stores the image and names it as the cover; Remove drops it', (
      tester,
    ) async {
      pickCover = () async => CoverImage('sky.png', Uint8List.fromList([1, 2, 3]));
      addTearDown(() => pickCover = pickCoverImage);
      final backend = await _openJournal(tester, {});
      await _tap(tester, find.text('Add cover'));
      expect(backend.covers['Journal.md'], 'cover1.png');
      expect(find.byType(PageCover), findsOneWidget);
      // The fake vault has no such file.
      expect(find.text('This cover image can’t be found.'), findsOneWidget);

      await _tap(tester, find.text('Remove cover'));
      await _settle(tester);
      expect(_saved(backend).containsKey('cover'), isFalse);
      expect(find.byType(PageCover), findsNothing);
    });

    testWidgets('a file that can’t be a cover says why', (tester) async {
      pickCover = () async => coverFrom('notes.txt', Uint8List(1), 1);
      addTearDown(() => pickCover = pickCoverImage);
      final backend = await _openJournal(tester, {});
      await _tap(tester, find.text('Add cover'));
      expect(
        find.text('Choose a PNG, JPEG, GIF, WebP or SVG image for the cover.'),
        findsOneWidget,
      );
      expect(backend.covers, isEmpty);
    });

    test('only images up to 100 MB can be covers', () {
      expect(coverFrom('a.JPG', Uint8List(1), 1), isA<CoverImage>());
      expect(coverFrom('a.svg', Uint8List(1), 1), isA<CoverImage>());
      expect(coverFrom('a.png', Uint8List(1), maxCoverBytes + 1), isA<CoverRefused>());
      expect(coverFrom('a', Uint8List(1), 1), isA<CoverRefused>());
    });
  });

  testWidgets('a page that can’t change shows its values with nothing to add or remove', (
    tester,
  ) async {
    final backend = FakeBackend()
      ..readOnly = true
      ..properties['Journal.md'] = {
        'status': 'done',
        'tags': ['work'],
      };
    await pumpShell(tester, backend: backend);
    await tester.tap(find.descendant(of: find.byType(RowBody), matching: find.text('Journal')));
    await tester.pumpAndSettle();

    expect(find.widgetWithText(StatusChip, 'Done'), findsOneWidget);
    expect(find.widgetWithText(TagChip, 'work'), findsOneWidget);
    expect(find.bySemanticsLabel('Remove tag work'), findsNothing);
    expect(find.bySemanticsLabel('Remove Status'), findsNothing);
    expect(find.text('Add a property'), findsNothing);
    expect(find.text('Add icon'), findsNothing);
  });

  testWidgets('a tag added redraws the bar, not the page’s art or the sidebar', (tester) async {
    await _openJournal(tester, {
      'tags': ['work'],
      'icon': '📄',
    });
    final counts = BuildCounts()..start();
    await tester.enterText(find.widgetWithText(TextField, 'Add tag'), 'idea');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(counts.of(PropertyBar), 1);
    expect(counts.of(PageArt), 0);
    expect(counts.of(TreeRowTile), 0);
  });
}
