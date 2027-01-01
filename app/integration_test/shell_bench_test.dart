// Times the shell's interactions on a generated 10,000-page vault (and 500 dated and Board
// pages for the calendar and Table) against docs/05 §6's budgets, 20 rounds each, through
// the real app-core in a throwaway home folder. Run in
// profile mode (README); BENCH_BUDGET_FACTOR=3 allows 3× the budgets on noisy machines.
import 'dart:io';

import 'package:cortexmd/src/calendar/calendar_dates.dart';
import 'package:cortexmd/src/editor/widgets/page_embed_block.dart';
import 'package:cortexmd/src/ui/page/page_links_footer.dart';
import 'package:cortexmd/src/state/calendar_list.dart';
import 'package:cortexmd/src/state/issues_state.dart';
import 'package:cortexmd/src/state/page_views.dart';
import 'package:cortexmd/src/state/sidebar_search.dart';
import 'package:cortexmd/src/ui/page/template_dialog.dart';
import 'package:cortexmd/src/ui/sidebar/search_results.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/state/tasks_state.dart';
import 'package:cortexmd/src/ui/calendar/calendar_view.dart';
import 'package:cortexmd/src/ui/calendar/event_popover.dart';
import 'package:cortexmd/src/folder/saved_views.dart';
import 'package:cortexmd/src/rust/api/saved_views.dart';
import 'package:cortexmd/src/ui/folder/folder_board.dart';
import 'package:cortexmd/src/ui/folder/folder_gallery.dart';
import 'package:cortexmd/src/ui/folder/folder_list.dart';
import 'package:cortexmd/src/ui/folder/folder_table.dart';
import 'package:cortexmd/src/ui/github/issue_parts.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/share/share_dialog.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/tasks/tasks_view.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import '../test/support/fake_backend.dart';
import '../test/support/fake_github.dart';
import '../test/support/shell_harness.dart';
import 'support/bench_vault.dart';
import 'support/frame_timer.dart';
import 'support/real_app.dart';

const _pages = 10000;
const _rounds = 20;
const _settle = Duration(milliseconds: 300);

const _budgets = {
  'Page switch': 100.0,
  'Tab switch': 50.0,
  'Palette open': 50.0,
  'Palette selection change': 16.0,
  'Sidebar expand/collapse': 50.0,
  'Tab reorder': 50.0,
  'Section fold': 50.0,
  // A view change reading the index, as a page switch reads a page.
  'Calendar month switch': 100.0,
  // A calendar shown or hidden from the list: the month redrawn without its events.
  'Calendar toggle a calendar': 50.0,
  // A popover reading its page, as the Share dialog opens.
  'Event popover open': 50.0,
  'Tasks view open': 100.0,
  'Table sort': 50.0,
  // A page's folder read whole, as a page switch reads a page.
  'Folder open, table': 100.0,
  'Folder open, kanban': 100.0,
  'Folder open, gallery': 100.0,
  'Folder open, list': 100.0,
  'Share dialog open': 50.0,
  // A page opened, then its foot's lists read from the index, as a page switch reads a page.
  'Mentioned in read, every page naming it': 100.0,
  'Page with 2 embeds open': 100.0,
  // Full text through app-core's index, results drawn; the typing pause left out.
  'Sidebar search, results shown': 50.0,
  'Collapse all': 50.0,
  'Template dialog open': 50.0,
};

// A page every generated page names ("some words to select"), Mentioned in's worst case,
// and a page embedding two others whole, both in view.
void _writeLinkPages(Directory vault) {
  File('${vault.path}/Words.md').writeAsStringSync('---\ntitle: Words\n---\n\nA short page.\n');
  File('${vault.path}/Embeds.md')
      .writeAsStringSync('---\ntitle: Embeds\n---\n\n![[Board]]\n\n![[Shelf]]\n');
  Directory('${vault.path}/templates').createSync();
  File('${vault.path}/templates/Meeting.md')
      .writeAsStringSync('---\ntitle: Meeting\n---\n\n# {{title}}\n\nOn {{date}}.\n');
}

double _budgetFactor() {
  final value = Platform.environment['BENCH_BUDGET_FACTOR'];
  if (value == null) return 1;
  final factor = double.tryParse(value);
  if (factor == null || factor < 1) {
    throw ArgumentError('BENCH_BUDGET_FACTOR must be a number of at least 1, not "$value"');
  }
  return factor;
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;

  testWidgets('shell interactions stay within budget on 10,000 pages', (tester) async {
    final factor = _budgetFactor();
    final home = throwawayHome();
    final pages = vaultPages(_pages);
    writeVault(Directory('${home.path}/CortexMD'), pages);
    writeViewPages(Directory('${home.path}/CortexMD'), todayDay());
    _writeLinkPages(Directory('${home.path}/CortexMD'));
    final workspace = await startRealApp(tester, home);
    final timer = FrameTimer();
    final tabs = workspace.tabs;
    final sidebar = workspace.sidebar;
    final palette = workspace.palette;
    Future<void> rest() => tester.pump(_settle);

    // Page switch: a different top-level page each round, read through app-core.
    final top = sidebar.rowsOf('local').value;
    for (var round = 0; round < _rounds; round++) {
      final row = top[round].row;
      await timer.time(
        'Page switch',
        () => workspace.openPage(row.path!, row.title),
        () => tabs.currentPath.value == row.path,
      );
      await rest();
    }

    // Tab switch: back and forth between two tabs holding pages.
    tabs.open(PageTarget(top[0].row.path!, top[0].row.title));
    await rest();
    final ids = [for (final tab in tabs.tabs.value) tab.id];
    for (var round = 0; round < _rounds; round++) {
      final id = ids[round % 2];
      await timer.time('Tab switch', () => tabs.select(id), () => tabs.activeId.value == id);
      await rest();
    }

    // Palette open, closed again between rounds.
    for (var round = 0; round < _rounds; round++) {
      await timer.time('Palette open', palette.show, () => palette.open.value);
      await rest();
      palette.hide();
      await rest();
    }

    // Selection change among the results of a search.
    palette.show();
    await palette.search('sync');
    await rest();
    for (var round = 0; round < _rounds; round++) {
      final expected = (palette.selected.value + 1) % palette.results.value.items.length;
      await timer.time(
        'Palette selection change',
        () => palette.move(1),
        () => palette.selected.value == expected,
      );
      await rest();
    }
    palette.hide();
    await rest();

    // Expand, then collapse, a top-level page with sub-pages.
    final parent = top.firstWhere((shown) => shown.row.descendants > 0).row;
    for (var round = 0; round < _rounds; round++) {
      final before = sidebar.rowsOf('local').value.length;
      await timer.time(
        'Sidebar expand/collapse',
        () => sidebar.toggle(parent.key),
        () => sidebar.rowsOf('local').value.length != before,
      );
      await rest();
    }

    // Move the last tab to the front, a third tab making each move a real one.
    tabs.open(PageTarget(top[1].row.path!, top[1].row.title));
    await rest();
    for (var round = 0; round < _rounds; round++) {
      final id = tabs.tabs.value.last.id;
      await timer.time('Tab reorder', () => tabs.move(id, 0), () => tabs.tabs.value.first.id == id);
      await rest();
    }

    // Fold, then unfold, the whole Local section.
    for (var round = 0; round < _rounds; round++) {
      final folded = sidebar.foldedOf('local').value;
      await timer.time(
        'Section fold',
        () => sidebar.toggleSection('local'),
        () => sidebar.foldedOf('local').value != folded,
      );
      await rest();
    }

    // Calendar: the month forward, then back, each read from the index.
    workspace.openCalendar();
    await tester.pumpAndSettle();
    final calendar = workspace.calendar;
    for (var round = 0; round < _rounds; round++) {
      final before = calendar.data.value;
      await timer.time(
        'Calendar month switch',
        () => calendar.step(round.isEven ? 1 : -1),
        () => calendar.data.value != before,
      );
      await rest();
    }

    // Calendar list: My events (the generated events' calendar) hidden, then shown again.
    final list = calendar.list;
    for (var round = 0; round < _rounds; round++) {
      final shown = list.isShown(CalendarList.myEvents);
      await timer.time(
        'Calendar toggle a calendar',
        () => list.toggle(CalendarList.myEvents),
        () => list.isShown(CalendarList.myEvents) != shown,
      );
      await rest();
    }

    // Event popover open: its page and the calendars read, its comments shown (Local, so no
    // attribution from the server).
    final chip = find.byType(EventChip).first;
    final dated = tester.widget<EventChip>(chip).event;
    for (var round = 0; round < _rounds; round++) {
      await timer.time(
        'Event popover open',
        () => showEventPopover(tester.element(chip), workspace, dated),
        () => find.text('No comments yet.').evaluate().isNotEmpty,
      );
      await rest();
      Navigator.of(tester.element(find.byType(EventPopover))).pop();
      await rest();
    }

    // Tasks view open, from a page tab: its 1,000 task lines read from the index and listed.
    final pageTab = tabs.activeId.value;
    for (var round = 0; round < _rounds; round++) {
      tabs.select(pageTab);
      await rest();
      final before = workspace.tasks.shown.value;
      await timer.time(
        'Tasks view open',
        workspace.openTasks,
        () =>
            workspace.tasks.shown.value != before &&
            workspace.tasks.shown.value is TasksLoaded &&
            find.byType(TaskRow).evaluate().isNotEmpty,
      );
      await rest();
    }

    // Table sort: the Board's 200 rows by priority, then reversed, sorted by vault-core.
    final board = sidebar.rowsOf('local').value.firstWhere((shown) => shown.row.title == 'Board');
    await workspace.openPage(board.row.path!, 'Board');
    workspace.views.set(board.row.path!, PageMode.table);
    await tester.pumpAndSettle();
    final folder = tester.widget<FolderTable>(find.byType(FolderTable)).folder;
    for (var round = 0; round < _rounds; round++) {
      final before = folder.rows.value;
      final view = folder.view.value;
      await timer.time(
        'Table sort',
        () => folder.change(
          view.copyWith(
            sorts: [FolderViewSort(property: 'priority', descending: round.isOdd)],
          ),
        ),
        () => folder.rows.value != before && find.byType(FolderTable).evaluate().isNotEmpty,
      );
      await rest();
    }
    workspace.views.set(board.row.path!, PageMode.document);
    await tester.pumpAndSettle();

    // Folder open: the Shelf's 500 sub-pages in each layout, from its document; their
    // relations resolved, and the Gallery's text read, by vault-core.
    final shelf = sidebar.rowsOf('local').value.firstWhere((shown) => shown.row.title == 'Shelf');
    final shelfPath = shelf.row.path!;
    await workspace.openPage(shelfPath, 'Shelf');
    await tester.pumpAndSettle();
    for (final (mode, layout) in [
      (PageMode.table, FolderTable),
      (PageMode.kanban, FolderBoard),
      (PageMode.gallery, FolderGallery),
      (PageMode.list, FolderList),
    ]) {
      for (var round = 0; round < _rounds; round++) {
        workspace.views.set(shelfPath, PageMode.document);
        await rest();
        await timer.time(
          'Folder open, ${pageViewName(mode).toLowerCase()}',
          () => workspace.views.set(shelfPath, mode),
          () =>
              find.byType(layout).evaluate().isNotEmpty &&
              find.text('Book 0').evaluate().isNotEmpty,
        );
        await rest();
      }
    }
    workspace.views.set(shelfPath, PageMode.document);
    await tester.pumpAndSettle();

    // Share dialog open: Local only here (no server), so it opens on its "can't share" state.
    final shell = tester.element(find.byType(Shell));
    for (var round = 0; round < _rounds; round++) {
      await timer.time(
        'Share dialog open',
        () => showShareDialog(shell, workspace, board.row.path!),
        () => find.byType(ShareDialog).evaluate().isNotEmpty,
      );
      await rest();
      Navigator.of(shell).pop();
      await rest();
    }

    // Mentioned in and embeds: each page opened from another, until its foot is read (a name on
    // every page gets no list) or its embeds show.
    bool footRead(String path) => tester
        .widgetList<PageLinksFooter>(find.byType(PageLinksFooter))
        .any((foot) => foot.links.path == path && !foot.links.view.value.loading);
    for (final (label, path, shown) in [
      ('Mentioned in read, every page naming it', 'Words.md', () => footRead('Words.md')),
      (
        'Page with 2 embeds open',
        'Embeds.md',
        () => find.byType(EmbeddedRows).evaluate().length == 2,
      ),
    ]) {
      for (var round = 0; round < _rounds; round++) {
        await workspace.openPage(top[0].row.path!, top[0].row.title);
        await rest();
        await timer.time(label, () => workspace.openPage(path, path.replaceAll('.md', '')), shown);
        await rest();
      }
    }

    // Sidebar search: two queries in turn, each searched in full and its results drawn.
    workspace.pageSearch.delay = Duration.zero;
    for (var round = 0; round < _rounds; round++) {
      final before = workspace.pageSearch.results.value;
      await timer.time(
        'Sidebar search, results shown',
        () => sidebar.search(round.isEven ? 'sync' : 'select'),
        () =>
            workspace.pageSearch.results.value != before &&
            workspace.pageSearch.results.value.status == SearchStatus.ready &&
            find.byType(SearchResultRow).evaluate().isNotEmpty,
      );
      await rest();
    }
    sidebar.search('');
    await rest();

    // Collapse all, with a page unfolded before each round.
    for (var round = 0; round < _rounds; round++) {
      sidebar.toggle(parent.key);
      await rest();
      final before = sidebar.rowsOf('local').value.length;
      await timer.time(
        'Collapse all',
        () => sidebar.collapseAll('local'),
        () => sidebar.rowsOf('local').value.length < before,
      );
      await rest();
    }

    // The template dialog, as the palette's New from template opens it.
    for (var round = 0; round < _rounds; round++) {
      await timer.time(
        'Template dialog open',
        () => showTemplateDialog(shell, workspace, 'templates/Meeting.md', 'Meeting'),
        () => find.byType(TemplateDialog).evaluate().isNotEmpty,
      );
      await rest();
      Navigator.of(shell).pop();
      await rest();
    }

    final samples = await timer.collect();
    final over = <String>[];
    final table = StringBuffer()
      ..writeln('Shell interactions on $_pages pages, $_rounds rounds, ms (budget ×$factor):')
      ..writeln('| Interaction | p50 | p95 | Budget (p95) | |')
      ..writeln('| :--- | ---: | ---: | ---: | :--- |');
    for (final MapEntry(key: label, value: budget) in _budgets.entries) {
      final times = samples[label]!;
      final p50 = percentile(times, 0.5);
      final p95 = percentile(times, 0.95);
      final ok = p95 <= budget * factor;
      if (!ok) over.add(label);
      table.writeln(
        '| $label | ${p50.toStringAsFixed(1)} | ${p95.toStringAsFixed(1)} '
        '| < ${budget.toStringAsFixed(0)} | ${ok ? 'within' : 'OVER'} |',
      );
    }
    // ignore: avoid_print
    print(table);
    expect(over, isEmpty, reason: 'p95 over budget: ${over.join(', ')}');
  }, timeout: const Timeout(Duration(minutes: 10)));

  // GitHub needs a token and the network, so these time the window over the in-memory
  // GitHub and admin calls: the drawing, not GitHub.
  testWidgets('GitHub screens stay within budget on 300 issues', (tester) async {
    final factor = _budgetFactor();
    final fake = FakeBackend();
    fake.github.list
      ..clear()
      ..addAll([
        for (var number = 300; number > 0; number--)
          summaryOf(number, 'Issue $number', labels: number % 3 == 0 ? const ['bug'] : const []),
      ]);
    // Not the user's, so the sidebar shows its lock.
    fake.github.readOnly.add('octo/notes');
    await pumpShell(tester, backend: fake);
    final workspace = shellWorkspace(tester);
    final timer = FrameTimer();
    Future<void> rest() => tester.pump(_settle);

    // Issues board open: from the List, each round.
    workspace.openIssues();
    await tester.pumpAndSettle();
    final issues = workspace.issuesOf('local');
    for (var round = 0; round < _rounds; round++) {
      await timer.time(
        'Issues board open',
        () => issues.showMode(IssuesMode.board),
        () => issues.shown.value is IssuesBoard && find.byType(IssueCard).evaluate().isNotEmpty,
      );
      await rest();
      issues.showMode(IssuesMode.list);
      await rest();
    }

    // Sidebar lock toggle: the GitHub group's lock pressed, unlocking octo/notes, then pressed
    // again, locking it; done once the lock's state shows.
    final lock = find.byKey(const ValueKey('github-lock-local'));
    for (var round = 0; round < _rounds; round++) {
      final unlocking = round.isEven;
      await timer.time(
        'Sidebar lock toggle',
        () => tester.widget<Pressable>(lock).onPressed!(),
        () => workspace.repoLocks.editable('octo/notes') == unlocking,
      );
      await rest();
    }

    // Admin screen open: a new tab reading the admin settings and the secrets.
    for (var round = 0; round < _rounds; round++) {
      await timer.time(
        'Admin screen open',
        () => workspace.openAdmin('octo/notes'),
        () => find.text('NPM_TOKEN').evaluate().isNotEmpty,
      );
      await rest();
      workspace.tabs.close(workspace.tabs.activeId.value);
      await rest();
    }

    final samples = await timer.collect();
    final over = <String>[];
    final table = StringBuffer()
      ..writeln('GitHub screens on 300 issues, $_rounds rounds, ms (budget ×$factor):')
      ..writeln('| Interaction | p50 | p95 | Budget (p95) | |')
      ..writeln('| :--- | ---: | ---: | ---: | :--- |');
    for (final MapEntry(key: label, value: budget) in _githubBudgets.entries) {
      final times = samples[label]!;
      final p50 = percentile(times, 0.5);
      final p95 = percentile(times, 0.95);
      final ok = p95 <= budget * factor;
      if (!ok) over.add(label);
      table.writeln(
        '| $label | ${p50.toStringAsFixed(1)} | ${p95.toStringAsFixed(1)} '
        '| < ${budget.toStringAsFixed(0)} | ${ok ? 'within' : 'OVER'} |',
      );
    }
    // ignore: avoid_print
    print(table);
    expect(over, isEmpty, reason: 'p95 over budget: ${over.join(', ')}');
  }, timeout: const Timeout(Duration(minutes: 5)));
}

const _githubBudgets = {
  // A view change, as Table sort.
  'Issues board open': 50.0,
  // The lock's icon, its tooltip and the views' write controls redrawn.
  'Sidebar lock toggle': 50.0,
  // A new tab reading its data, as a page switch.
  'Admin screen open': 100.0,
};
