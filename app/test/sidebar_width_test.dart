// The sidebar on a tablet as the text grows: it leaves the page most of the window, and each
// section's heading still shows its name, its badge and its buttons.
import 'package:cortexmd/src/rust/api/spaces.dart';
import 'package:cortexmd/src/ui/kit/app_icons.dart';
import 'package:cortexmd/src/ui/kit/pressable.dart';
import 'package:cortexmd/src/ui/kit/tokens.dart' show Font;
import 'package:cortexmd/src/ui/shell.dart';
import 'package:cortexmd/src/ui/sidebar/section_heading.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_backend.dart';
import 'support/shell_harness.dart';

SpaceInfo _space(String name, String role) => SpaceInfo(
  slug: name.toLowerCase(),
  name: name,
  role: role,
  agents: 'read_write',
  archived: false,
  members: 2,
  repos: const [],
);

FakeBackend _withSpaces() =>
    FakeBackend(paired: true)
      ..spaceList.addAll([_space('Research', 'owner'), _space('Garden', 'viewer')]);

Future<void> _open(WidgetTester tester, double width, double scale) async {
  tester.platformDispatcher.textScaleFactorTestValue = scale;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  // Tall enough to build every section.
  await pumpShell(tester, backend: _withSpaces(), size: Size(width, 2400));
}

void main() {
  final android = TargetPlatformVariant.only(TargetPlatform.android);

  testWidgets('a computer’s page tree keeps its fold arrows clear of the scrollbar', (
    tester,
  ) async {
    await pumpShell(tester, backend: _withSpaces(), size: const Size(1280, 800));
    final tree = find.descendant(
      of: find.byType(SidebarPane),
      matching: find.byType(CustomScrollView),
    );
    final bar = tester.getRect(find.descendant(of: tree, matching: find.byType(Scrollbar)));
    final arrows = find.descendant(of: tree, matching: find.byIcon(AppIcons.collapsed));
    expect(arrows, findsWidgets);
    for (final arrow in arrows.evaluate()) {
      final button = find.ancestor(
        of: find.byElementPredicate((element) => element == arrow),
        matching: find.byType(Pressable),
      );
      // A Material scrollbar is 8 wide, 2 from the edge.
      expect(tester.getRect(button.first).right, lessThanOrEqualTo(bar.right - 10));
    }
  }, variant: TargetPlatformVariant.desktop());

  for (final scale in const [1.0, 1.3, 1.6, 2.0]) {
    testWidgets('an upright tablet’s page keeps most of the window at ${scale}x', (tester) async {
      await _open(tester, 768, scale);
      final pane = tester.getSize(find.byType(SidebarPane)).width;
      expect(pane, lessThanOrEqualTo(768 * 0.375 + 1));
    }, variant: android);

    testWidgets('a space’s heading shows its name, badge and buttons at ${scale}x', (tester) async {
      await _open(tester, 768, scale);
      for (final (name, badge) in const [('Research', 'Owner'), ('Garden', 'Can view')]) {
        final heading = find.widgetWithText(SectionHeading, name);
        final drawn = tester.renderObject<RenderParagraph>(
          find.descendant(of: heading, matching: find.text(name)),
        );
        // Whole, or its first five letters and more.
        expect(drawn.size.width, greaterThan(5 * Font.small * scale), reason: name);
        expect(
          find.descendant(of: heading, matching: find.text(badge)).hitTestable(),
          findsOneWidget,
        );
        expect(
          find.descendant(of: heading, matching: find.byIcon(AppIcons.more)).hitTestable(),
          findsOneWidget,
        );
      }
    }, variant: android);
  }
}
