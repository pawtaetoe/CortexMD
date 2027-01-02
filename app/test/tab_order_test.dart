// Tab goes through the window a part at a time, what it reaches is always in sight, and it gets
// out of everything it gets into: the page's text, History, the comments and the Bin's rows.
import 'dart:convert';

import 'package:cortexmd/src/editor/editor_controller.dart';
import 'package:cortexmd/src/editor/model/selection.dart';
import 'package:cortexmd/src/editor/widgets/editor_view.dart';
import 'package:cortexmd/src/editor/widgets/line_row.dart';
import 'package:cortexmd/src/editor/widgets/table_block.dart';
import 'package:cortexmd/src/editor/widgets/threads_panel.dart';
import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/page_links.dart';
import 'package:cortexmd/src/rust/api/review.dart';
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/folder/folder_view.dart';
import 'package:cortexmd/src/ui/history/history_sheet.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/choice_strip.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/page/breadcrumbs.dart';
import 'package:cortexmd/src/ui/page/conflict_compare.dart';
import 'package:cortexmd/src/ui/page/note_view.dart';
import 'package:cortexmd/src/ui/page/page_menu.dart';
import 'package:cortexmd/src/ui/settings/settings_view.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:cortexmd/src/ui/views/bin_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/editor_harness.dart';
import 'support/fake_backend.dart';
import 'support/shell_harness.dart';
import 'support/sweep.dart';
import 'support/tiptap.dart';

const _leaveHint = 'Press Escape, then Tab, to leave the text.';
const _history = 'History';

FocusNode get _focus => FocusManager.instance.primaryFocus!;

T? _around<T extends Widget>() => _focus.context!.findAncestorWidgetOfExactType<T>();

// What the button with the focus says: its label, else its text.
String? _focusedButton() {
  final button = _around<Pressable>();
  if (button == null) return null;
  final words = find.descendant(of: find.byWidget(button), matching: find.byType(Text));
  return button.label ?? (words.evaluate().firstOrNull?.widget as Text?)?.data;
}

// The rows of a page, whatever holds the focus in them.
bool get _inText => _around<LineRow>() != null;

Future<void> _tab(WidgetTester tester, {bool back = false}) async {
  await press(tester, LogicalKeyboardKey.tab, shift: back);
  await tester.pumpAndSettle();
}

// Presses Enter on the button reading `label`, with the focus put on it.
Future<void> _enterOn(WidgetTester tester, Finder label) async {
  Focus.of(tester.element(label)).requestFocus();
  await tester.pump();
  await press(tester, LogicalKeyboardKey.enter);
  await tester.pumpAndSettle();
}

// Whether all of the focused control shows, in the window and in every scroller around it.
bool _inSight(WidgetTester tester) {
  final control = _focus.rect;
  final boxes = [Offset.zero & tester.view.physicalSize];
  _focus.context!.visitAncestorElements((element) {
    if (element.widget is Scrollable) {
      final box = element.renderObject! as RenderBox;
      boxes.add(box.localToGlobal(Offset.zero) & box.size);
    }
    return true;
  });
  return boxes.every(
    (box) =>
        control.left >= box.left - 1 &&
        control.top >= box.top - 1 &&
        control.right <= box.right + 1 &&
        control.bottom <= box.bottom + 1,
  );
}

FakeBackend _longTree(int pages) {
  final backend = FakeBackend();
  for (var at = 0; at < pages; at++) {
    final name = 'Page ${'$at'.padLeft(2, '0')}';
    backend.pages['local']!['$name.md'] = name;
  }
  return backend;
}

Map<String, Object?> _lines(int count) => doc([for (var at = 0; at < count; at++) p('Line $at.')]);

Map<String, Object?> _table() => {
  'type': 'table',
  'content': [
    for (final (kind, cells) in [
      ('tableHeader', ['A', 'B']),
      ('tableCell', ['1', '2']),
    ])
      {
        'type': 'tableRow',
        'content': [
          for (final cell in cells)
            {
              'type': kind,
              'content': [p(cell)],
            },
        ],
      },
  ],
};

Finder _cell(String words) =>
    find.descendant(of: find.byType(TableBlock), matching: find.text(words));

const _linking = LinkingPage(path: 'Projects.md', title: 'Projects', snippet: 'See [[Journal]].');

FakeBackend _linked() => FakeBackend()..linking[editorPage] = [_linking];

void main() {
  group('Tab through the window', () {
    testDesktop('keeps to one part at a time, and what it reaches shows', (tester) async {
      await pumpShell(tester, backend: _longTree(24), size: const Size(1440, 600));
      final parts = <String>[];
      final buttons = <String?>[];
      for (var at = 0; at < 110; at++) {
        await _tab(tester);
        final part = _around<Sidebar>() != null
            ? 'sidebar'
            : _around<TabStrip>() != null
            ? 'tabs'
            : _around<MainArea>() != null
            ? 'view'
            : 'none';
        if (parts.lastOrNull != part) parts.add(part);
        buttons.add(_focusedButton());
        expect(_inSight(tester), isTrue, reason: 'Tab ${at + 1}: ${buttons.last}');
      }
      // Once round from the start, into the sidebar again.
      expect(parts, ['sidebar', 'tabs', 'view', 'sidebar']);
      final name = buttons.indexOf('Page 20');
      expect(buttons.sublist(name, name + 4), [
        'Page 20',
        'Options for Page 20',
        'Add a page inside Page 20',
        'Page 21',
      ]);
    });

    testDesktop('back up the sidebar scrolls to what it reaches too', (tester) async {
      await pumpShell(tester, backend: _longTree(24), size: const Size(1440, 600));
      Focus.of(tester.element(find.text('Bin'))).requestFocus();
      await tester.pump();
      for (var at = 0; at < 60; at++) {
        await _tab(tester, back: true);
        expect(_inSight(tester), isTrue, reason: 'Shift+Tab ${at + 1}: ${_focusedButton()}');
      }
    });

    testDesktop('through Settings reaches its last control and comes back', (tester) async {
      await pumpShell(tester);
      shellWorkspace(tester).tabs.open(const SettingsTarget());
      await tester.pumpAndSettle();
      Focus.of(tester.element(find.text('Dark'))).requestFocus();
      await tester.pump();
      for (final back in [false, true]) {
        final reached = <String?>[];
        while (_around<SettingsView>() != null) {
          expect(_inSight(tester), isTrue, reason: 'back: $back, ${_focusedButton()}');
          reached.add(_focusedButton());
          expect(reached.length, lessThan(60), reason: 'goes round inside Settings');
          await _tab(tester, back: back);
        }
        // The list comes before the page beside it.
        expect(
          reached,
          containsAll([
            'Dark',
            'Large text',
            if (back) ...['Account', 'GitHub'],
          ]),
        );
        // Back in from the far end.
        await _tab(tester, back: !back);
      }
    });
  });

  group('Escape, then Tab, leaves the text', () {
    // From inside the text, with a page linking here below it.
    Future<void> leavesBothWays(WidgetTester tester, Future<void> Function() enter) async {
      for (final back in [false, true]) {
        await enter();
        expect(_inText, isTrue);
        await press(tester, LogicalKeyboardKey.escape);
        await tester.pumpAndSettle();
        await _tab(tester, back: back);
        expect(_inText, isFalse, reason: 'back: $back');
        final list = tester.getRect(find.byType(LineRow).first);
        back
            ? expect(_focus.rect.bottom, lessThanOrEqualTo(list.top))
            : expect(_focusedButton(), contains('Projects'));
        expect(_inSight(tester), isTrue);
      }
    }

    testDesktop('from a paragraph', (tester) async {
      final (editor, _) = await openPage(tester, _lines(3), backend: _linked());
      await leavesBothWays(tester, () => caret(tester, editor, 1, 2));
      expect(editor.selectingBlocks, isFalse);
    });

    testDesktop('from a code block', (tester) async {
      final body = doc([
        p('Above.'),
        node('codeBlock', [text('x = 1')], {'language': null}),
      ]);
      final (editor, _) = await openPage(tester, body, backend: _linked());
      await leavesBothWays(tester, () => caret(tester, editor, 1, 2));
    });

    testDesktop('from a table’s cell', (tester) async {
      final body = doc([p('Above.'), _table(), p('Below.')]);
      final (editor, _) = await openPage(tester, body, backend: _linked());
      await leavesBothWays(tester, () async {
        await tester.tap(_cell('1'));
        await tester.pumpAndSettle();
      });
      expect(jsonDecode(editor.toJsonString()), body);
    });

    testDesktop('from an equation', (tester) async {
      final body = doc([
        p('Above.'),
        {
          'type': 'blockMath',
          'attrs': {'latex': 'x^2'},
        },
      ]);
      await openPage(tester, body, backend: _linked());
      await leavesBothWays(tester, () async {
        await tester.tap(
          find.byWidgetPredicate(
            (widget) => widget is Pressable && widget.label == 'Edit equation',
          ),
        );
        await tester.pumpAndSettle();
      });
    });

    testDesktop('at once where the page can’t be edited', (tester) async {
      final (editor, _) = await openPage(
        tester,
        _lines(3),
        backend: _linked()
          ..rights[editorPage] = const PageRights(access: EditAccess.read, startsThreads: false),
      );
      for (final back in [false, true]) {
        await caret(tester, editor, 1, 2);
        expect(_inText, isTrue);
        await _tab(tester, back: back);
        expect(_inText, isFalse, reason: 'back: $back');
      }
    });

    testDesktop('from the middle of a long page, which stays where it is', (tester) async {
      final (editor, _) = await openPage(tester, _lines(200));
      editor.setSelection(DocSelection.collapsed(DocPosition(editor.idAt(100), 0)));
      await tester.pumpAndSettle();
      final list = tester
          .state<ScrollableState>(
            find.descendant(of: find.byType(EditorView), matching: find.byType(Scrollable)).first,
          )
          .position;
      final at = list.pixels;
      expect(at, greaterThan(0));
      await press(tester, LogicalKeyboardKey.escape);
      await _tab(tester, back: true);
      expect(_focusedButton(), 'Page menu');
      expect(list.pixels, at);
    });

    testDesktop('but Tab while typing still indents, and stays', (tester) async {
      final body = doc([
        bullets([
          [p('One')],
          [p('Two')],
        ]),
      ]);
      final (editor, _) = await openPage(tester, body);
      await caret(tester, editor, 1, 3);
      final line = _focus;
      await _tab(tester);
      expect(
        bodyOf(editor),
        doc([
          bullets([
            [
              p('One'),
              bullets([
                [p('Two')],
              ]),
            ],
          ]),
        ]),
      );
      expect(_focus, line);
    });

    testDesktop('Enter after a table’s Escape types below it', (tester) async {
      final (editor, _) = await openPage(tester, doc([p('Above.'), _table(), p('Below.')]));
      await tester.tap(_cell('1'));
      await tester.pumpAndSettle();
      await press(tester, LogicalKeyboardKey.escape);
      await press(tester, LogicalKeyboardKey.enter);
      expect(editor.selection, DocSelection.collapsed(DocPosition(editor.idAt(2), 0)));
      expect(
        find.descendant(of: find.byType(TableBlock), matching: find.byType(TextField)),
        findsNothing,
      );
    });

    testDesktop('is what a screen reader hears, on the focused line alone', (tester) async {
      final semantics = tester.ensureSemantics();
      List<String> hinted() => [
        for (final node
            in find.semantics
                .byPredicate((node) => node.getSemanticsData().hint.contains(_leaveHint))
                .evaluate())
          node.getSemanticsData().value,
      ];
      final (editor, _) = await openPage(tester, _lines(3));
      expect(hinted(), isEmpty);
      await caret(tester, editor, 1, 0);
      await tester.pumpAndSettle();
      expect(hinted(), ['Line 1.']);
      semantics.dispose();
    });
  });

  group('History', () {
    // Journal with more versions than the sheet shows, History opened with Enter.
    Future<void> openHistory(WidgetTester tester) async {
      final backend = FakeBackend()
        ..versions[editorPage] = [
          for (var at = 0; at < 30; at++)
            PageVersion(hash: 'v$at', replacedAt: 1765180800 - at * 3600, actor: 'human'),
        ];
      await openPage(tester, _lines(3), backend: backend);
      await _enterOn(tester, find.byIcon(AppIcons.history));
    }

    testDesktop('takes the focus, keeps Tab in sight, and gives the focus back', (tester) async {
      await openHistory(tester);
      expect(_focusedButton(), 'Close history');
      for (var at = 0; at < 3; at++) {
        await _tab(tester, back: true);
        expect(_focusedButton(), endsWith('replaced by you'));
        expect(_inSight(tester), isTrue);
      }
      // An open version's Restore comes after it.
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      await _tab(tester);
      expect(_focusedButton(), 'Restore');
      expect(_inSight(tester), isTrue);
      await press(tester, LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.byType(HistorySheet), findsNothing);
      expect(_focusedButton(), _history);
    });

    testDesktop('leaves the focus where a click put it', (tester) async {
      await openHistory(tester);
      await tester.tapAt(tester.getTopLeft(find.byType(LineRow).last) + const Offset(80, 12));
      await tester.pump();
      expect(_inText, isTrue);
      final line = _focus;
      shellWorkspace(tester).history.value = null;
      await tester.pumpAndSettle();
      expect(_focus, line);
    });
  });

  testDesktop('Compare versions opens with the focus on its close button', (tester) async {
    final backend = FakeBackend();
    backend.pages['local']!['Journal.conflict-1.md'] = 'Journal (conflict copy)';
    backend.conflicts['Journal.conflict-1.md'] = editorPage;
    await pumpShell(tester, backend: backend);
    await tester.tap(
      find.descendant(of: find.byType(RowBody), matching: find.text('Journal (conflict copy)')),
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(of: find.byType(PageTools), matching: find.byIcon(AppIcons.more)),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Compare with original…'));
    await tester.pumpAndSettle();
    expect(_around<ConflictCompare>(), isNotNull);
    expect(_focusedButton(), 'Close compare');
  });

  group('Comments', () {
    Future<void> openReviewed(WidgetTester tester) async {
      final backend = FakeBackend()
        ..reviews[editorPage] = 'review'
        ..threads['review'] = [
          const ReviewThread(
            id: 'c1',
            title: '“Line 1.”',
            comments: [ThreadComment(id: 'm1', writer: 'Agent', text: 'Shorter?')],
            onPage: true,
          ),
        ];
      await openPage(tester, _lines(3), backend: backend);
    }

    testDesktop('closed, have no stop for Tab and nothing to read out', (tester) async {
      final semantics = tester.ensureSemantics();
      await openReviewed(tester);
      expect(find.bySemanticsLabel('Close comments'), findsNothing);
      Focus.of(tester.element(find.byIcon(AppIcons.history))).requestFocus();
      await tester.pump();
      for (var at = 0; at < 60; at++) {
        await _tab(tester);
        expect(_around<ThreadsPanel>(), isNull, reason: 'Tab ${at + 1}');
        // Out of the text, which keeps Tab.
        if (_inText && _around<Pressable>() == null) await press(tester, LogicalKeyboardKey.escape);
      }
      semantics.dispose();
    });

    testDesktop('opened and closed by keyboard, take the focus along', (tester) async {
      await openReviewed(tester);
      await _enterOn(tester, find.text('1 comment'));
      expect(_focusedButton(), 'Close comments');
      expect(_around<ThreadsPanel>(), isNotNull);
      await press(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(_focusedButton(), 'Open comments');
    });
  });

  group('The Bin', () {
    Future<FakeBackend> openBin(
      WidgetTester tester,
      List<String> pages, {
      bool paired = false,
    }) async {
      final backend = FakeBackend(paired: paired);
      for (final page in pages) {
        await backend.binPage('$page.md');
      }
      await pumpShell(tester, backend: backend);
      shellWorkspace(tester).openBin('local');
      await tester.pumpAndSettle();
      return backend;
    }

    testDesktop('restores one page after another from the keyboard', (tester) async {
      // Newest first: Reading list, Journal, Projects.
      final backend = await openBin(tester, ['Projects', 'Journal', 'Reading list'], paired: true);
      await _enterOn(tester, find.text('Restore').first);
      for (final left in [1, 0]) {
        expect(_focusedButton(), 'Restore');
        await press(tester, LogicalKeyboardKey.enter);
        await tester.pumpAndSettle();
        expect(backend.binned['local'], hasLength(left));
      }
      // Nothing is left, so on to the sides' switch above.
      expect(_around<ChoiceStrip<dynamic>>() ?? _around<BinView>(), isNotNull);
    });

    testDesktop('goes to the row before once the last is deleted', (tester) async {
      final backend = await openBin(tester, ['Projects', 'Journal', 'Reading list']);
      await _enterOn(tester, find.text('Delete forever…').last);
      await tester.tap(find.text('Delete forever'));
      await tester.pumpAndSettle();
      expect(backend.binned['local'], hasLength(2));
      expect(_focusedButton(), 'Delete forever');
      expect(_inSight(tester), isTrue);
    });

    testDesktop('moves no focus for a click', (tester) async {
      await openBin(tester, ['Projects', 'Journal']);
      final before = _focus;
      await tester.tap(find.text('Restore').first);
      await tester.pumpAndSettle();
      expect(_focus, before);
    });
  });

  group('A page’s header bar', () {
    // Below the bar at every size, so no text of the page runs through it.
    Future<void> staysClear(WidgetTester tester, Type view, PageMode mode) => sweep(
      tester,
      widths: sweepWidths.where((width) => width >= 768),
      open: () async {
        final backend = FakeBackend()..bodies['Projects.md'] = jsonEncode(_lines(60));
        await pumpShell(tester, backend: backend);
        final workspace = shellWorkspace(tester);
        workspace.views.set('Projects.md', mode);
        await workspace.openPage('Projects.md', 'Projects');
        await tester.pumpAndSettle();
      },
      check: (at) async {
        final page = tester.getRect(
          find.descendant(of: find.byType(view), matching: find.byType(Scrollable)).first,
        );
        expect(
          tester.getRect(find.byType(PageTools)).bottom,
          lessThanOrEqualTo(page.top),
          reason: at,
        );
        expect(
          tester.getRect(find.byType(Breadcrumbs)).bottom,
          lessThanOrEqualTo(page.top),
          reason: at,
        );
      },
    );

    testWidgets('stands clear of a document', (tester) async {
      await staysClear(tester, EditorView, PageMode.document);
    });

    testWidgets('stands clear of a folder view', (tester) async {
      await staysClear(tester, FolderView, PageMode.list);
    });

    // The save line's 20 px below the bar on a computer; on a tablet a folder starts at the bar.
    for (final (on, room, test) in [('computer', 20, testDesktop), ('tablet', 0, testWidgets)]) {
      test('takes no more room than it needs on a $on', (tester) async {
        await openPage(tester, _lines(3));
        final bar = tester.getRect(find.byType(PageTools)).bottom;
        expect(tester.getTopLeft(find.byType(SaveLine)).dy, bar);
        shellWorkspace(tester).views.set('Projects.md', PageMode.list);
        await shellWorkspace(tester).openPage('Projects.md', 'Projects');
        await tester.pumpAndSettle();
        final name = find.descendant(of: find.byType(FolderView), matching: find.text('Projects'));
        expect(tester.getTopLeft(name.first).dy, bar + room);
      });
    }
  });
}
