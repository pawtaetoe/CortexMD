// Screenshots of the third parity round, in SHOT_DIR, light then dark, over the test fakes:
// conflict-notice-<theme>.png (a conflict copy naming its page, marked in the sidebar),
// conflict-compare-<theme>.png (Compare versions), history-<theme>.png (History with a row by
// each actor, one open), vault-switcher-<theme>.png (the vault panel), space-menu-<theme>.png
// (an owner's space menu) and vault-notices-<theme>.png (the network, renamed and
// space-removed notices). Skips when SHOT_DIR is unset (README).
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:cortexmd/src/rust/api/app.dart';
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/rust/api/vaults.dart';
import 'package:cortexmd/src/state/appearance.dart';
import 'package:cortexmd/src/state/vault_notices.dart';
import 'package:cortexmd/src/ui/app.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/shell.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import '../test/support/fake_backend.dart';

const _settle = Duration(milliseconds: 600);
const _copy = 'Journal.conflict-1.md';

Future<void> _shoot(GlobalKey boundary, String path) async {
  final render = boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  final image = await render.toImage();
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  File(path).writeAsBytesSync(png!.buffer.asUint8List());
}

// Closes the open menu or panel, never the window.
Future<void> _escape(WidgetTester tester) async {
  await Navigator.of(tester.element(find.byType(Shell))).maybePop();
  await tester.pump(_settle);
}

// Presses the control screen readers name `label`, as a click on it would.
Future<void> _press(WidgetTester tester, Pattern label) async {
  final control = find.ancestor(of: find.bySemanticsLabel(label), matching: find.byType(Pressable));
  tester.widget<Pressable>(control.first).onPressed!();
  await tester.pump(_settle);
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  final out = Platform.environment['SHOT_DIR'];

  testWidgets('screenshots of conflicts, the vault switcher, the space menu and notices', (
    tester,
  ) async {
    final backend = FakeBackend(paired: true)
      ..spaceList.add(
        const SpaceInfo(
          slug: 'team',
          name: 'Team',
          role: 'owner',
          agents: 'read_write',
          archived: false,
          members: 3,
          repos: [],
        ),
      )
      ..pages['space:team'] = {'space:team:Plans.md': 'Plans'};
    backend.pages['local']![_copy] = 'Journal (conflict copy)';
    backend.conflicts[_copy] = 'Journal.md';
    // One version replaced by each kind of actor.
    backend.versions['Journal.md'] = [
      for (final (at, actor) in ['agent', 'human', 'sync', 'outside'].indexed)
        PageVersion(hash: 'v$at', replacedAt: 1765180800 - at * 3600, actor: actor),
    ];
    final boundary = GlobalKey();
    tester.view
      ..physicalSize = const Size(1440, 900)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      RepaintBoundary(
        key: boundary,
        child: CortexMdApp(start: () async => backend),
      ),
    );
    await tester.pump(_settle);
    final workspace = tester.widget<Shell>(find.byType(Shell)).workspace;
    await workspace.refreshTrees();

    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      final name = theme.name;
      workspace.appearance.setTheme(theme);

      await workspace.openPage(_copy, 'Journal (conflict copy)');
      await tester.pump(_settle);
      await _shoot(boundary, '$out/conflict-notice-$name.png');

      await tester.tap(find.text('Compare').first);
      await tester.pump(_settle);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/conflict-compare-$name.png');
      await _escape(tester);

      await workspace.openPage('Journal.md', 'Journal');
      await tester.pump(_settle);
      workspace.history.value = 'Journal.md';
      await tester.pump(_settle);
      await tester.tap(find.text('Replaced by your agent'));
      await tester.pump(_settle);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/history-$name.png');
      workspace.history.value = null;
      await tester.pump(_settle);

      await _press(tester, RegExp('^Notes folder: '));
      await tester.pump(_settle);
      await _shoot(boundary, '$out/vault-switcher-$name.png');
      await _escape(tester);

      await _press(tester, 'Team menu');
      await _shoot(boundary, '$out/space-menu-$name.png');
      await _escape(tester);
    }

    final notices = workspace.vaultNotices;
    notices.network.value = true;
    notices.renames.value = const VaultRenames(
      [
        RenamedPage(from: 'Plans: 2027.md', to: 'Plans 2027.md', linksUpdated: true),
        RenamedPage(from: 'Q&A?.md', to: 'Q&A.md', linksUpdated: true),
      ],
      [],
      [KeptName(path: 'Drafts/Locked.md', reason: 'inUse')],
    );
    notices.spaceRemoved(jsonEncode({'slug': 'book-club', 'name': 'Book club', 'kept': 0}));
    await workspace.openPage('Journal.md', 'Journal');
    for (final theme in [ThemeChoice.light, ThemeChoice.dark]) {
      workspace.appearance.setTheme(theme);
      await tester.pump(_settle);
      await _shoot(boundary, '$out/vault-notices-${theme.name}.png');
    }
  }, skip: out == null);
}
