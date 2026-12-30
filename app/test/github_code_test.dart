// A section's Code tab (Phase D): one tab with a strip of Files, Commits, Branches and
// Releases & tags, a branch picker, the file tree (whole, or one folder at a time when GitHub
// cut it short), the kinds of file, commits paged 30 with a commit's diff, releases and tags,
// and an open Branches tab coming back as Code with Branches chosen.
import 'dart:convert';
import 'dart:typed_data';

import 'package:cortexmd/src/rust/api/github_code.dart';
import 'package:cortexmd/src/state/tabs_state.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/choice_strip.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart';
import 'package:cortexmd/src/ui/github/branches_view.dart';
import 'package:cortexmd/src/ui/github/code_parts.dart';
import 'package:cortexmd/src/ui/github/code_view.dart';
import 'package:cortexmd/src/ui/github/commits_view.dart';
import 'package:cortexmd/src/ui/github/diff_view.dart';
import 'package:cortexmd/src/ui/github/files_view.dart';
import 'package:cortexmd/src/ui/tabs/tab_strip.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

// A 1 x 1 PNG.
final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==',
);

Future<FakeBackend> _openCode(
  WidgetTester tester, {
  FakeBackend? backend,
  CodeItem? item,
  Size size = const Size(1440, 900),
}) async {
  final fake = await pumpShell(tester, backend: backend, size: size);
  shellWorkspace(tester).openCode(localSection, item);
  await tester.pumpAndSettle();
  return fake;
}

Finder _inCode(String text) =>
    find.descendant(of: find.byType(CodeView), matching: find.text(text));

Finder _strip(String text) =>
    find.descendant(of: find.byType(ChoiceStrip<CodeItem>), matching: find.text(text));

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

// Opens `src` and then `src/main.rs`, whose answer the test set.
Future<void> _openMain(WidgetTester tester) async {
  await _tap(tester, _inCode('src'));
  await _tap(tester, _inCode('main.rs'));
}

void main() {
  group('sizes', () {
    test('are said in the unit that keeps them short', () {
      expect(sizeWords(0), '0 B');
      expect(sizeWords(999), '999 B');
      expect(sizeWords(1000), '1 KB');
      expect(sizeWords(1500), '1.5 KB');
      expect(sizeWords(52428800), '52 MB');
    });
  });

  group('the Code tab', () {
    testWidgets('has the strip, and opens at Files', (tester) async {
      await _openCode(tester);
      for (final item in ['Files', 'Commits', 'Branches', 'Releases & tags']) {
        expect(_strip(item), findsOneWidget, reason: item);
      }
      expect(find.byType(FilesView), findsOneWidget);
      expect(tabTitle(shellWorkspace(tester).tabs.current.value), 'Code');
    });

    testWidgets('fills a wide window', (tester) async {
      await _openCode(tester, size: const Size(2560, 1440));
      final view = tester.getRect(find.byType(CodeView));
      final refresh = tester.getRect(_inCode('Refresh'));
      // The actions sit at the right edge, past only the view's side padding.
      expect(view.right - refresh.right, lessThan(80));
    });

    testWidgets('opens at the item asked, and the sidebar’s Code keeps the strip where it was', (
      tester,
    ) async {
      await _openCode(tester, item: CodeItem.commits);
      expect(_inCode('Commit number 45'), findsOneWidget);
      final workspace = shellWorkspace(tester);
      workspace.openCode(localSection);
      await tester.pumpAndSettle();
      expect(_inCode('Commit number 45'), findsOneWidget);
      expect((workspace.tabs.current.value as CodeTarget).item, CodeItem.commits);
    });

    testWidgets('an open Branches tab survives as Code with Branches chosen', (tester) async {
      await pumpShell(tester);
      final workspace = shellWorkspace(tester);
      // As an older build kept it.
      final saved = {
        'active': 1,
        'tabs': [
          {'view': 'new'},
          {'view': 'branches', 'section': 'local', 'name': 'Local'},
        ],
      };
      workspace.tabs.restore(saved, (_) => true);
      await tester.pumpAndSettle();
      expect(workspace.tabs.current.value, isA<CodeTarget>());
      expect(find.byType(BranchesView), findsOneWidget);
      expect(find.text('feature/week'), findsOneWidget);
    });

    testWidgets('the strip moves between items, and Branches is the existing view', (tester) async {
      await _openCode(tester);
      await _tap(tester, _strip('Branches'));
      expect(find.byType(BranchesView), findsOneWidget);
      expect(find.text('feature/week'), findsOneWidget);
      expect(find.text('3 ahead, 1 behind'), findsOneWidget);
      expect(find.byType(BranchPicker), findsNothing);

      await _tap(tester, _strip('Files'));
      expect(find.byType(FilesView), findsOneWidget);
      expect(_inCode('README.md'), findsOneWidget);
      // The tab saves where the strip is.
      final workspace = shellWorkspace(tester);
      expect((workspace.tabs.current.value as CodeTarget).item, CodeItem.files);
    });

    testWidgets('a branch picked reads that branch in Files and in Commits', (tester) async {
      final fake = await _openCode(tester);
      expect(fake.github.treeReads.single, ('main', null));

      await _tap(
        tester,
        find.descendant(of: find.byType(BranchPicker), matching: find.text('main')),
      );
      await _tap(tester, find.text('feature/week'));
      expect(fake.github.treeReads.last, ('feature/week', null));

      await _tap(tester, _strip('Commits'));
      expect(fake.github.commitReads.last, ('feature/week', 1));
    });

    testWidgets('says why when a token is missing, and when the branches can’t be read', (
      tester,
    ) async {
      final fake = FakeBackend()..github.token = 'none';
      await _openCode(tester, backend: fake);
      expect(
        _inCode('Add a GitHub token in Settings → Advanced to bring in branches.'),
        findsOneWidget,
      );
      expect(find.byType(FilesView), findsNothing);
    });
  });

  group('Files', () {
    testWidgets('lists the root with folders first, and opens a folder in place', (tester) async {
      final fake = await _openCode(tester);
      final tops = [
        for (final name in ['docs', 'src', 'README.md']) tester.getTopLeft(_inCode(name)).dy,
      ];
      expect(tops, [...tops]..sort());
      expect(_inCode('guide.md'), findsNothing);

      await _tap(tester, _inCode('docs'));
      expect(_inCode('guide.md'), findsOneWidget);
      // The whole tree came in one read, so opening a folder reads nothing.
      expect(fake.github.treeReads, hasLength(1));

      await _tap(tester, _inCode('docs'));
      expect(_inCode('guide.md'), findsNothing);
    });

    testWidgets('a truncated tree reads a folder when it is first opened', (tester) async {
      final backend = FakeBackend();
      backend.github.treeTruncated = true;
      await _openCode(tester, backend: backend);
      expect(_inCode('src'), findsOneWidget);
      expect(_inCode('main.rs'), findsNothing);

      await _tap(tester, _inCode('src'));
      expect(backend.github.treeReads.last, ('main', 'src'));
      expect(_inCode('main.rs'), findsOneWidget);
      expect(_inCode('logo.png'), findsOneWidget);

      // Closing and opening again uses what it has.
      final reads = backend.github.treeReads.length;
      await _tap(tester, _inCode('src'));
      expect(_inCode('main.rs'), findsNothing);
      await _tap(tester, _inCode('src'));
      expect(_inCode('main.rs'), findsOneWidget);
      expect(backend.github.treeReads, hasLength(reads));
    });

    testWidgets('a folder that won’t open says why and stays closed', (tester) async {
      final backend = FakeBackend();
      backend.github.treeTruncated = true;
      await _openCode(tester, backend: backend);
      backend.github.liveOffline = true;
      await _tap(tester, _inCode('src'));
      expect(find.text('GitHub can’t be reached.'), findsOneWidget);
      expect(_inCode('main.rs'), findsNothing);
      expect(_inCode('README.md'), findsOneWidget);
    });

    testWidgets('Try again brings the tree after a failed read', (tester) async {
      final backend = FakeBackend();
      backend.github.liveOffline = true;
      await _openCode(tester, backend: backend);
      // The branch list is read first, so it is the one that says so.
      expect(find.text('Branches need a connection.'), findsOneWidget);
      backend.github.liveOffline = false;
      await _tap(tester, _inCode('Try again'));
      expect(_inCode('README.md'), findsOneWidget);
    });

    testWidgets('Markdown is drawn as a page', (tester) async {
      final backend = FakeBackend();
      // The fake codec hands Markdown back as it came, so give it a page's own JSON.
      backend.github.fileAnswers['README.md'] = FileContent(
        path: 'README.md',
        size: 120,
        kind: 'markdown',
        text: docJson(['Hello from the readme.']),
        url: 'https://github.com/octo/notes/blob/main/README.md',
      );
      await _openCode(tester, backend: backend);
      await _tap(tester, _inCode('README.md'));
      expect(find.text('Hello from the readme.'), findsOneWidget);
      expect(backend.github.fileReads.single, ('main', 'README.md'));
    });

    testWidgets('Markdown the codec can’t read shows as text', (tester) async {
      final backend = FakeBackend();
      backend.github.fileAnswers['README.md'] = const FileContent(
        path: 'README.md',
        size: 12,
        kind: 'markdown',
        text: '# Title\n\nplain words',
        url: 'https://github.com/octo/notes/blob/main/README.md',
      );
      await _openCode(tester, backend: backend);
      await _tap(tester, _inCode('README.md'));
      expect(find.textContaining('plain words'), findsOneWidget);
    });

    testWidgets('text shows in monospace with line numbers', (tester) async {
      await _openCode(tester);
      await _openMain(tester);
      expect(find.text('first line'), findsOneWidget);
      expect(find.text('second line'), findsOneWidget);
      expect(find.text('1'), findsOneWidget);
      expect(find.text('2'), findsOneWidget);
      expect(tester.widget<Text>(find.text('first line')).style?.fontFamily, Font.mono);
      expect(find.text('20 B'), findsOneWidget);
    });

    testWidgets('an image is shown', (tester) async {
      final backend = FakeBackend();
      backend.github.fileAnswers['src/main.rs'] = FileContent(
        path: 'src/main.rs',
        size: 70,
        kind: 'image',
        bytes: Uint8List.fromList(_png),
        url: 'https://github.com/octo/notes/blob/main/src/main.rs',
      );
      await _openCode(tester, backend: backend);
      await _openMain(tester);
      expect(find.byType(Image), findsOneWidget);
    });

    testWidgets('a Git LFS pointer named as an image says so, not a broken image', (tester) async {
      final backend = FakeBackend();
      backend.github.fileAnswers['src/logo.png'] = FileContent(
        path: 'src/logo.png',
        size: 130,
        kind: 'image',
        bytes: Uint8List.fromList(
          utf8.encode(
            'version https://git-lfs.github.com/spec/v1\n'
            'oid sha256:4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393\n'
            'size 12345\n',
          ),
        ),
        url: 'https://github.com/octo/notes/blob/main/src/logo.png',
      );
      await _openCode(tester, backend: backend);
      await _tap(tester, _inCode('src'));
      await _tap(tester, _inCode('logo.png'));
      expect(find.byType(Image), findsNothing);
      expect(find.textContaining('logo.png is stored with Git LFS'), findsOneWidget);
    });

    testWidgets('an image that won’t decode says so, not a broken image', (tester) async {
      final backend = FakeBackend();
      backend.github.fileAnswers['src/logo.png'] = FileContent(
        path: 'src/logo.png',
        size: 8,
        kind: 'image',
        bytes: Uint8List.fromList(utf8.encode('not a png')),
        url: 'https://github.com/octo/notes/blob/main/src/logo.png',
      );
      await _openCode(tester, backend: backend);
      await _tap(tester, _inCode('src'));
      await _tap(tester, _inCode('logo.png'));
      // Decoding runs outside the fake clock.
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 100)));
      await tester.pumpAndSettle();
      expect(find.textContaining('Can’t show logo.png.'), findsOneWidget);
      expect(find.byIcon(Icons.broken_image), findsNothing);
    });

    testWidgets('a binary file and a file over 1 MB say so and link to GitHub', (tester) async {
      final backend = FakeBackend();
      backend.github.fileAnswers['src/main.rs'] = const FileContent(
        path: 'src/main.rs',
        size: 4000,
        kind: 'binary',
        url: 'https://github.com/octo/notes/blob/main/src/main.rs',
      );
      backend.github.fileAnswers['src/logo.png'] = const FileContent(
        path: 'src/logo.png',
        size: 5000000,
        kind: 'too_large',
        url: 'https://github.com/octo/notes/blob/main/src/logo.png',
      );
      await _openCode(tester, backend: backend);
      await _openMain(tester);
      expect(find.text('This is a binary file. It isn’t shown here.'), findsOneWidget);

      await _tap(tester, _inCode('logo.png'));
      expect(find.text('This file is over 1 MB, too large to show here.'), findsOneWidget);
      expect(find.text('5 MB'), findsOneWidget);
      await _tap(tester, _inCode('View on GitHub'));
      expect(backend.openedLinks, ['https://github.com/octo/notes/blob/main/src/logo.png']);
    });

    testWidgets('a phone’s file takes the tree’s place, with a way back', (tester) async {
      await _openCode(tester, size: const Size(400, 800));
      await _tap(tester, _inCode('src'));
      await _tap(tester, _inCode('main.rs'));
      expect(find.text('first line'), findsOneWidget);
      expect(_inCode('README.md'), findsNothing);

      await _tap(tester, find.byIcon(AppIcons.back));
      expect(_inCode('README.md'), findsOneWidget);
      expect(find.text('first line'), findsNothing);
    });
  });

  group('Commits', () {
    testWidgets('page 30 at a time, with Load more', (tester) async {
      final fake = await _openCode(tester, item: CodeItem.commits);
      expect(fake.github.commitReads, [('main', 1)]);
      expect(_inCode('Commit number 45'), findsOneWidget);

      final list = find.descendant(of: find.byType(CommitsView), matching: find.byType(Scrollable));
      await tester.scrollUntilVisible(_inCode('Load more'), 300, scrollable: list);
      await _tap(tester, _inCode('Load more'));
      expect(fake.github.commitReads, [('main', 1), ('main', 2)]);
      // 45 commits in all: the second page is the last, so there is no more to load.
      expect(_inCode('Load more'), findsNothing);
      await tester.scrollUntilVisible(_inCode('Commit number 1'), 300, scrollable: list);
      expect(_inCode('Commit number 1'), findsOneWidget);
    });

    testWidgets('a commit opens with its message and its diff, and Back returns', (tester) async {
      final fake = await _openCode(tester, item: CodeItem.commits);
      await _tap(tester, _inCode('Commit number 45'));
      expect(fake.github.commitDetailReads, [fake.github.commitList.first.sha]);
      expect(find.text('Commit number 45'), findsOneWidget);
      expect(find.text('Why it changed.'), findsOneWidget);
      expect(find.text('lib/week.dart'), findsOneWidget);
      expect(find.text('final all = true;'), findsOneWidget);
      // A commit's diff takes no comments.
      expect(find.byType(DiffView), findsOneWidget);
      await tester.tap(find.text('final all = true;'));
      await tester.pumpAndSettle();
      expect(
        find.descendant(of: find.byType(CodeView), matching: find.byType(TextField)),
        findsNothing,
      );

      await _tap(tester, find.byIcon(AppIcons.back));
      expect(_inCode('Commit number 44'), findsOneWidget);
    });

    testWidgets('say when a branch has none', (tester) async {
      final backend = FakeBackend();
      backend.github.commitList = [];
      await _openCode(tester, backend: backend, item: CodeItem.commits);
      expect(find.text('No commits on main.'), findsOneWidget);
    });

    testWidgets('say when GitHub can’t be reached, with Try again', (tester) async {
      final backend = FakeBackend();
      backend.github.liveOffline = true;
      await _openCode(tester, backend: backend, item: CodeItem.commits);
      // The branch list is read first, so it is the one that says so.
      expect(find.text('Branches need a connection.'), findsOneWidget);
      backend.github.liveOffline = false;
      await _tap(tester, _inCode('Try again'));
      expect(_inCode('Commit number 45'), findsOneWidget);
    });
  });

  group('Releases & tags', () {
    testWidgets('lists releases with chips, notes and downloads, and the tags', (tester) async {
      final fake = await _openCode(tester, item: CodeItem.releases);
      expect(find.text('Notes 0.3.1'), findsOneWidget);
      expect(find.text('v0.4.0-rc1'), findsNWidgets(2));
      expect(find.text('Draft'), findsOneWidget);
      expect(find.text('Pre-release'), findsOneWidget);
      expect(find.textContaining('Notion import'), findsOneWidget);
      expect(find.text('notes-linux.AppImage'), findsOneWidget);
      expect(find.text('52 MB'), findsOneWidget);
      // Tags: name, commit, date when it has one.
      expect(find.text('v0.3.0'), findsOneWidget);
      expect(find.text('abcdef1'), findsOneWidget);
      expect(find.text('1234567'), findsOneWidget);
      // A release’s tag shows on its card and in the tag list.
      expect(find.text('v0.3.1'), findsNWidgets(2));

      await _tap(tester, find.text('notes-linux.AppImage'));
      expect(fake.openedLinks, [
        'https://github.com/octo/notes/releases/download/v0.3.1/notes-linux.AppImage',
      ]);
    });

    testWidgets('say when there are none', (tester) async {
      final backend = FakeBackend();
      backend.github
        ..releaseList = []
        ..tagList = [];
      await _openCode(tester, backend: backend, item: CodeItem.releases);
      expect(find.text('No releases yet.'), findsOneWidget);
      expect(find.text('No tags yet.'), findsOneWidget);
    });
  });
}
