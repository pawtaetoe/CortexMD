// Focus seen and heard: the ring shows on a button of any fill, the field with the focus is one
// named node holding its value, and the command palette keeps the focus until it closes.
import 'dart:async';
import 'dart:ui' as ui;

import 'package:cortexmd/src/core/incoming_shares.dart';
import 'package:cortexmd/src/folder/property_types.dart';
import 'package:cortexmd/src/rust/api/people.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/calendar/new_event_dialog.dart';
import 'package:cortexmd/src/ui/github/diff_comments.dart';
import 'package:cortexmd/src/ui/github/issue_title.dart';
import 'package:cortexmd/src/ui/join_sheet.dart';
import 'package:cortexmd/src/ui/kit/buttons.dart';
import 'package:cortexmd/src/ui/kit/chosen_row.dart';
import 'package:cortexmd/src/ui/kit/popup.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/page/property_fields.dart';
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:cortexmd/src/ui/share/share_dialog.dart';
import 'package:cortexmd/src/ui/share_sheet.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/spaces/space_dialogs.dart';
import 'package:cortexmd/src/ui/tasks/new_task_dialog.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'shell_test.dart' show openPalette, sidebarRow;
import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

const _team = SpaceInfo(
  slug: 'team',
  name: 'Team',
  role: 'owner',
  agents: 'read_write',
  archived: false,
  members: 1,
  repos: [],
);

const _link = JoinLink(
  server: 'https://other.example.com',
  host: 'other.example.com',
  code: 'K7QDM-2XPWB',
  reset: false,
  device: false,
);

const _native = 'Projects/Native app.md';

// WCAG's contrast ratio of two opaque colours.
double _contrast(Color a, Color b) {
  final (x, y) = (a.computeLuminance(), b.computeLuminance());
  return x > y ? (x + 0.05) / (y + 0.05) : (y + 0.05) / (x + 0.05);
}

// The colours painted at `points` of the window.
Future<List<Color>> _painted(WidgetTester tester, List<Offset> points) async {
  final layer = tester.binding.renderViews.single.debugLayer! as OffsetLayer;
  final size = tester.view.physicalSize;
  final bytes = await tester.runAsync(() async {
    final image = await layer.toImage(Offset.zero & size);
    final data = await image.toByteData(format: ui.ImageByteFormat.rawRgba);
    image.dispose();
    return data!;
  });
  return [
    for (final point in points)
      if ((point.dy.floor() * size.width.toInt() + point.dx.floor()) * 4 case final at)
        Color.fromARGB(
          bytes!.getUint8(at + 3),
          bytes.getUint8(at),
          bytes.getUint8(at + 1),
          bytes.getUint8(at + 2),
        ),
  ];
}

void _brightness(WidgetTester tester, Brightness brightness) {
  tester.platformDispatcher.platformBrightnessTestValue = brightness;
  addTearDown(tester.platformDispatcher.clearPlatformBrightnessTestValue);
}

// The text fields that a screen reader finds the focus on.
List<SemanticsData> _focusedFields() => [
  for (final node
      in find.semantics
          .byPredicate(
            (node) =>
                node.getSemanticsData().flagsCollection.isFocused == ui.Tristate.isTrue &&
                node.getSemanticsData().flagsCollection.isTextField,
          )
          .evaluate())
    node.getSemanticsData(),
];

// Types into `field` and expects the node with the focus to say its name and what it holds.
Future<void> _expectHeard(WidgetTester tester, Finder field, String label, String typed) async {
  final hidden = tester.widget<TextField>(field).obscureText;
  await tester.enterText(field, typed);
  await tester.pump();
  final heard = _focusedFields();
  expect(heard, hasLength(1), reason: label);
  expect(heard.single.label.split('\n').first, label);
  expect(heard.single.value, hidden ? '•' * typed.length : typed);
}

void main() {
  group('the focus ring', () {
    for (final brightness in Brightness.values) {
      for (final (words, tone) in [
        ('Add task', ButtonTone.primary),
        ('Cancel', ButtonTone.quiet),
        ('Delete for good', ButtonTone.destructive),
      ]) {
        testDesktop('is on all four sides of $words in ${brightness.name}', (tester) async {
          _brightness(tester, brightness);
          tester.view
            ..physicalSize = const Size(400, 200)
            ..devicePixelRatio = 1;
          addTearDown(tester.view.reset);
          final focus = FocusNode();
          addTearDown(focus.dispose);
          await tester.pumpWidget(
            MaterialApp(
              home: Center(
                child: SizedBox(
                  width: 200,
                  height: 40,
                  child: LabelButton(words, tone: tone, focusNode: focus, onPressed: () {}),
                ),
              ),
            ),
          );
          final palette = brightness == Brightness.dark ? Palette.dark : Palette.light;
          final edge = tester.getRect(find.byType(LabelButton));
          List<Offset> sides(double inset) => [
            edge.topCenter + Offset(0, inset),
            edge.bottomCenter - Offset(0, inset),
            edge.centerLeft + Offset(inset, 0),
            edge.centerRight - Offset(inset, 0),
          ];
          focus.requestFocus();
          await tester.pump();
          expect(await _painted(tester, sides(1)), everyElement(palette.focus));
          expect(await _painted(tester, sides(2.5)), everyElement(palette.raised));
          expect(_contrast(palette.focus, palette.raised), greaterThanOrEqualTo(3));
        });
      }
    }

    testDesktop('stays away on a mouse click', (tester) async {
      await tester.pumpWidget(
        MaterialApp(
          home: Center(child: LabelButton('Cancel', onPressed: () {})),
        ),
      );
      await tester.tap(find.text('Cancel'), kind: PointerDeviceKind.mouse);
      await tester.pumpAndSettle();
      final edge = tester.getRect(find.byType(LabelButton));
      final painted = await _painted(tester, [edge.centerLeft + const Offset(1, 0)]);
      expect(painted.single, isNot(Palette.light.focus));
    });
  });

  group('the field with the focus says its name and what it holds', () {
    final dialogs =
        <(String, Future<Object?> Function(BuildContext context, Workspace workspace), String)>[
          (
            'New event',
            (context, workspace) => showNewEvent(
              context,
              day: '2026-12-08',
              calendar: workspace.calendar,
              workspace: workspace,
            ),
            'Title',
          ),
          (
            'Join',
            (context, workspace) =>
                showPanel<void>(context, (_) => JoinSheet(workspace: workspace, link: _link)),
            'Choose a password',
          ),
          ('New space', showNewSpace, 'Name'),
          (
            'Members',
            (context, workspace) => showMembers(context, workspace, _team),
            'Name or email',
          ),
          ('New task', showNewTask, 'Task'),
          (
            'Share',
            (context, workspace) => showShareDialog(context, workspace, 'server:Team notes.md'),
            'Name or email',
          ),
        ];
    for (final (name, open, label) in dialogs) {
      testWidgets('in $name', (tester) async {
        final semantics = tester.ensureSemantics();
        await pumpShell(
          tester,
          backend: FakeBackend(paired: true)
            ..spaceList.add(_team)
            ..members['team'] = [],
        );
        unawaited(open(tester.element(find.byType(Shell)), shellWorkspace(tester)));
        await tester.pumpAndSettle();
        final field = find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField));
        await _expectHeard(tester, field.first, label, 'grace');
        await tester.pumpAndSettle();
        semantics.dispose();
      });
    }

    testWidgets('in Settings, the server’s address', (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpShell(tester);
      shellWorkspace(tester).tabs.open(const SettingsTarget());
      await tester.pumpAndSettle();
      final field = find.descendant(
        of: find.ancestor(of: find.text('Server address'), matching: find.byType(Column)).first,
        matching: find.byType(TextField),
      );
      await tester.ensureVisible(field.first);
      await _expectHeard(tester, field.first, 'Server address', 'notes.example.com');
      semantics.dispose();
    });

    testWidgets('on a page: its title, a number and its tags', (tester) async {
      final semantics = tester.ensureSemantics();
      final backend = FakeBackend()
        ..properties[_native] = {
          'tags': ['ui'],
          'Estimate': 1,
        }
        ..propertyDefs['Projects.md'] = [definition('Estimate', PropertyType.number)];
      await pumpShell(tester, backend: backend);
      await shellWorkspace(tester).openPage(_native, 'Native app');
      await tester.pumpAndSettle();

      final title = find.byWidgetPredicate(
        (widget) => widget is TextField && widget.controller?.text == 'Native app',
      );
      await _expectHeard(tester, title, 'Page title', 'Native apps');
      // Still a heading to jump to.
      expect(_focusedFields().single.flagsCollection.isHeader, isTrue);
      await _expectHeard(
        tester,
        find.descendant(of: find.byType(TypedField), matching: find.byType(TextField)),
        'Estimate',
        '4',
      );
      await _expectHeard(
        tester,
        find.descendant(of: find.byType(TagsField), matching: find.byType(TextField)),
        'Tags',
        'needs',
      );
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      semantics.dispose();
    });

    testWidgets('in the sidebar’s search and an incoming share’s', (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpShell(tester);
      await _expectHeard(
        tester,
        find.descendant(of: find.byType(Sidebar), matching: find.byType(TextField)),
        'Search pages',
        'plan',
      );
      await tester.pumpAndSettle();

      unawaited(
        showShareSheet(
          tester.element(find.byType(Shell)),
          shellWorkspace(tester),
          const IncomingShare(text: 'A line'),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Add to a page…'));
      await tester.pumpAndSettle();
      await _expectHeard(
        tester,
        find.descendant(of: find.byType(PanelCard), matching: find.byType(TextField)),
        'Find a page',
        'plan',
      );
      await tester.pump(const Duration(seconds: 1));
      await tester.pumpAndSettle();
      semantics.dispose();
    });

    testWidgets('in a review comment and an issue’s title', (tester) async {
      final semantics = tester.ensureSemantics();
      final words = TextEditingController();
      addTearDown(words.dispose);
      await tester.pumpWidget(
        MaterialApp(
          home: Material(
            child: CommentField(controller: words, label: 'Comment on line 4'),
          ),
        ),
      );
      await _expectHeard(tester, find.byType(TextField), 'Comment on line 4', 'Looks right');

      await tester.pumpWidget(
        MaterialApp(
          home: Material(
            child: IssueTitle(title: 'Crash', editable: true, onSave: (_) {}, onRefused: () {}),
          ),
        ),
      );
      await tester.tap(find.text('Crash'));
      await tester.pumpAndSettle();
      await _expectHeard(tester, find.byType(TextField), 'Title', 'Crash on start');
      semantics.dispose();
    });

    testWidgets('a password’s Show stays a button of its own', (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpShell(tester);
      unawaited(
        showPanel<void>(
          tester.element(find.byType(Shell)),
          (_) => JoinSheet(workspace: shellWorkspace(tester), link: _link),
        ),
      );
      await tester.pumpAndSettle();
      expect(
        tester.getSemantics(find.bySemanticsLabel(RegExp('^Show')).first),
        isSemantics(isButton: true, isTextField: false),
      );
      semantics.dispose();
    });
  });

  group('the command palette', () {
    for (final brightness in Brightness.values) {
      testDesktop('marks the chosen row at its start in ${brightness.name}', (tester) async {
        _brightness(tester, brightness);
        await pumpShell(tester);
        await openPalette(tester);
        await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
        await tester.pumpAndSettle();

        final chosen = tester.getRect(
          find.byWidgetPredicate((widget) => widget is ChosenBar && widget.chosen),
        );
        final [bar, panel] = await _painted(tester, [
          chosen.centerLeft + const Offset(1, 0),
          chosen.centerLeft - const Offset(3, 0),
        ]);
        expect(_contrast(bar, panel), greaterThanOrEqualTo(3));
      });
    }

    testDesktop('keeps Tab, and Escape closes it and gives the focus back', (tester) async {
      await pumpShell(tester);
      final row = Focus.of(tester.element(sidebarRow('Journal')))..requestFocus();
      await tester.pump();
      expect(row.hasPrimaryFocus, isTrue);

      await openPalette(tester);
      // In its field, as it holds no other stop.
      final field = find.descendant(
        of: find.byType(CommandPalette),
        matching: find.byType(TextField),
      );
      bool inside() => tester.widget<TextField>(field).focusNode!.hasPrimaryFocus;
      for (final shift in [false, true]) {
        for (var tab = 0; tab < 10; tab++) {
          if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
          await tester.sendKeyEvent(LogicalKeyboardKey.tab);
          if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
          await tester.pump();
          expect(inside(), isTrue, reason: 'Tab ${tab + 1}, shift $shift');
        }
      }
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.byType(CommandPalette), findsNothing);
      expect(row.hasPrimaryFocus, isTrue);
    });
  });
}
