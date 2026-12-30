// Blueprint is agents only (docs/design.md): under lib/, only the hand widgets and review
// files read `palette.agent` or `palette.agentWash`.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

final _agent = RegExp(r'[Pp]alette(\.light|\.dark|\.of\([^)]*\))?\s*\.agent(Wash)?\b');

const _allowed = {
  'lib/src/editor/widgets/inline_look.dart',
  'lib/src/editor/widgets/thread_margin.dart',
  'lib/src/editor/widgets/threads_cards.dart',
  'lib/src/ui/kit/hands.dart',
};

void main() {
  test('only hand widgets and review files take the agent’s colours', () {
    final found = {
      for (final file in Directory('lib').listSync(recursive: true).whereType<File>())
        if (file.path.endsWith('.dart') && _agent.hasMatch(file.readAsStringSync()))
          file.path.replaceAll(r'\', '/'),
    };

    expect(found, _allowed);
  });
}
