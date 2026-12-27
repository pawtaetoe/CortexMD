// The vault switcher (docs/03 §5): the vaults opened here, switching to one, which starts the
// window over, and Open another folder…, which checks the folder and asks first.
import 'dart:async';

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/vaults.dart';
import 'package:cortexmd/src/state/workspace.dart';
import 'package:cortexmd/src/ui/palette/command_palette.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/sidebar.dart';
import 'package:cortexmd/src/ui/sidebar/tree_row.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

Workspace _workspace(WidgetTester tester) => tester.widget<Shell>(find.byType(Shell)).workspace;

Future<void> _openPanel(WidgetTester tester) async {
  await tester.tap(find.bySemanticsLabel('Notes folder: vault. Switch notes folder'));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('the vault button lists the vaults without redrawing the sidebar', (tester) async {
    await pumpShell(tester);
    final counts = BuildCounts()..start();
    await _openPanel(tester);
    expect(find.text('Notes folders'), findsOneWidget);
    expect(find.bySemanticsLabel('vault, open'), findsOneWidget);
    expect(find.text('Work notes'), findsOneWidget);
    expect(find.text('/home/me/Work notes'), findsOneWidget);
    expect(counts.of(Sidebar), 0);
    expect(counts.of(SideSection), 0);
    expect(counts.of(RowBody), 0);
  });

  testWidgets('choosing a listed vault opens it and starts the window over', (tester) async {
    final backend = await pumpShell(tester);
    final before = _workspace(tester);
    await _openPanel(tester);
    await tester.tap(find.bySemanticsLabel('Open Work notes'));
    await tester.pumpAndSettle();
    expect(backend.vaultsOpened, ['/home/me/Work notes']);
    expect(find.text('Notes folders'), findsNothing);
    expect(identical(_workspace(tester), before), isFalse);
  });

  testWidgets('a listed vault that fails stays put and says why', (tester) async {
    final backend = await pumpShell(tester);
    backend.vaultFailures.add(
      const BridgeError(code: 'NOT_FOUND', message: 'Couldn’t open “Work notes”. It moved.'),
    );
    final before = _workspace(tester);
    await _openPanel(tester);
    await tester.tap(find.bySemanticsLabel('Open Work notes'));
    await tester.pumpAndSettle();
    expect(find.text('Couldn’t open “Work notes”. It moved.'), findsOneWidget);
    expect(find.text('Open another folder…'), findsOneWidget);
    expect(identical(_workspace(tester), before), isTrue);
  });

  testWidgets('Open another folder… asks before using a folder of notes', (tester) async {
    final backend = await pumpShell(tester);
    _workspace(tester).pickFolder = () async => '/home/me/Recipes';
    await _openPanel(tester);
    await tester.tap(find.text('Open another folder…'));
    await tester.pumpAndSettle();
    expect(backend.foldersChecked, ['/home/me/Recipes']);
    expect(find.textContaining('Use “Recipes” as your notes folder?'), findsOneWidget);
    expect(find.textContaining('its 12 Markdown files as pages'), findsOneWidget);

    await tester.tap(find.text('Use this folder'));
    await tester.pumpAndSettle();
    expect(backend.vaultsOpened, ['chosen']);
  });

  testWidgets('a folder picked after the panel was closed opens nothing', (tester) async {
    final backend = await pumpShell(tester);
    final picked = Completer<String?>();
    _workspace(tester).pickFolder = () => picked.future;
    backend.folderChoice = const FolderChoice(
      status: 'ready',
      name: 'Recipes',
      message: '',
      network: false,
      folder: '/home/me/Recipes',
      notes: 12,
      more: false,
    );
    await _openPanel(tester);
    await tester.tap(find.text('Open another folder…'));
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Notes folders'), findsNothing);

    picked.complete('/home/me/Recipes');
    await tester.pumpAndSettle();
    expect(backend.foldersChecked, ['/home/me/Recipes']);
    expect(backend.vaultsOpened, isEmpty);
  });

  testWidgets('the palette’s Open notes folder… goes straight to the picker', (tester) async {
    final backend = await pumpShell(tester);
    _workspace(tester).pickFolder = () async => '/home/me/Recipes';
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(CommandPalette), 'notes folder');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Open notes folder…'));
    await tester.pumpAndSettle();
    expect(backend.foldersChecked, ['/home/me/Recipes']);
    expect(find.textContaining('Use “Recipes” as your notes folder?'), findsOneWidget);
  });

  testWidgets('a cancelled pick changes nothing; a refused folder offers another', (tester) async {
    final backend = await pumpShell(tester);
    final workspace = _workspace(tester);
    workspace.pickFolder = () async => null;
    await _openPanel(tester);
    await tester.tap(find.text('Open another folder…'));
    await tester.pumpAndSettle();
    expect(backend.foldersChecked, isEmpty);
    expect(find.text('Open another folder…'), findsOneWidget);

    workspace.pickFolder = () async => '/';
    backend.folderChoice = const FolderChoice(
      status: 'refused',
      name: '',
      message: 'Choose a folder inside your home folder, not the whole drive or home folder.',
      network: false,
      folder: '',
      notes: 0,
      more: false,
    );
    await tester.tap(find.text('Open another folder…'));
    await tester.pumpAndSettle();
    expect(find.textContaining('not the whole drive'), findsOneWidget);
    expect(find.text('Choose another folder…'), findsOneWidget);
    expect(backend.vaultsOpened, isEmpty);
  });

  testWidgets('a vault that can’t open says why, and Remove takes it off the list', (tester) async {
    final backend = FakeBackend()
      ..vaults = const [
        KnownVault(root: '/vault', name: 'vault', open: true),
        KnownVault(
          root: '/media/usb/Old',
          name: 'Old',
          open: false,
          unavailable: 'The folder isn’t there anymore.',
        ),
      ];
    await pumpShell(tester, backend: backend);
    await _openPanel(tester);
    expect(find.text('The folder isn’t there anymore.'), findsOneWidget);
    await tester.tap(find.text('Remove'));
    await tester.pumpAndSettle();
    expect(find.text('Old'), findsNothing);
    expect(backend.vaults.single.name, 'vault');
  });

  testWidgets('two missing folders of one name are told apart by their paths', (tester) async {
    const gone = 'The folder isn’t there anymore.';
    const paths = [
      '/media/usb/Notes',
      '/media/backup/Archive of everything from the old computer/Documents/2025/December/Notes',
    ];
    final backend = FakeBackend()
      ..vaults = [
        const KnownVault(root: '/vault', name: 'vault', open: true),
        for (final path in paths)
          KnownVault(root: path, name: 'Notes', open: false, unavailable: gone),
      ];
    await pumpShell(tester, backend: backend);
    await _openPanel(tester);
    for (final (at, path) in paths.indexed) {
      expect(
        tester.getTopLeft(find.text(gone).at(at)).dy,
        greaterThanOrEqualTo(tester.getBottomLeft(find.text(path)).dy),
      );
      expect(tester.renderObject<RenderParagraph>(find.text(path)).didExceedMaxLines, isFalse);
    }
    await tester.tap(find.text('Remove').last);
    await tester.pumpAndSettle();
    expect(find.text(paths.first), findsOneWidget);
    expect(find.text(paths.last), findsNothing);
  });
}
