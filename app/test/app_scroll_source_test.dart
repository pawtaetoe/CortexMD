// Every scroll view under lib/ takes the app's one scroll setup (ui/kit/app_scroll.dart): none
// sets its own physics, scroll behaviour or scrollbar unless it is listed here with a reason.
// A sideways list asks for the page's scrollbar with `AppScrollbar`.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

// What takes a list off the shared setup.
final _optOut = RegExp(
  r'\bphysics:|\bscrollBehavior:|\bScrollConfiguration\b|\b(Raw|Cupertino)?Scrollbar\(',
);

// The setup itself.
const _kit = {'lib/src/ui/kit/app_scroll.dart', 'lib/src/ui/kit/wheel_scroll.dart'};

// file: (opt-outs in it, why).
const _allowed = {
  // Sets the app's behaviour, for every list.
  'lib/src/ui/app.dart': (1, 'MaterialApp.scrollBehavior: AppScrollBehavior'),
  // An embedded page lays out in full; the page's own list scrolls it.
  'lib/src/editor/widgets/page_embed_block.dart': (1, 'NeverScrollableScrollPhysics'),
  // The loading skeleton is clipped to the pane, never scrolled.
  'lib/src/ui/kit/skeleton.dart': (1, 'NeverScrollableScrollPhysics'),
  // Passes the app's own physics on to the positions it makes.
  'lib/src/ui/kit/scroll_away_header.dart': (1, 'physics: physics'),
};

void main() {
  test('no scroll view opts out of the app’s scroll setup unless listed', () {
    final found = <String, int>{};
    for (final file in Directory('lib').listSync(recursive: true).whereType<File>()) {
      final path = file.path.replaceAll(r'\', '/');
      if (!path.endsWith('.dart') || _kit.contains(path)) continue;
      final count = _optOut.allMatches(file.readAsStringSync()).length;
      if (count > 0) found[path] = count;
    }

    expect(found, {for (final MapEntry(:key, :value) in _allowed.entries) key: value.$1});
  });
}
