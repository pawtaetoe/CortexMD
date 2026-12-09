// One hunk of a line diff: removed lines red with −, added lines green with +, as the React
// app's DiffHunks. `spoken` names each side for screen readers ("Theirs:", "Yours:"), so a
// side doesn't hang on its colour.
import 'package:flutter/widgets.dart';

import '../rust/api/spaces.dart';
import 'tokens.dart';

class DiffHunk extends StatelessWidget {
  const DiffHunk({super.key, required this.lines, this.spoken = const {}});

  final List<DiffLine> lines;
  // Words read before a line, by its kind.
  final Map<String, String> spoken;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Container(
      margin: const EdgeInsets.only(top: Space.xs),
      decoration: BoxDecoration(
        color: palette.codeFill,
        borderRadius: BorderRadius.circular(Space.radiusSm),
        border: Border.all(color: palette.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final line in lines)
            Container(
              color: switch (line.kind) {
                'added' => palette.ok.withAlpha(36),
                'removed' => palette.error.withAlpha(30),
                _ => null,
              },
              padding: const EdgeInsets.symmetric(horizontal: Space.sm, vertical: 1),
              child: Text(
                '${switch (line.kind) {
                  'added' => '+ ',
                  'removed' => '- ',
                  _ => '  ',
                }}${line.text}',
                semanticsLabel: spoken.containsKey(line.kind)
                    ? '${spoken[line.kind]} ${line.text}'
                    : null,
                style: TextStyle(
                  fontSize: Font.small,
                  height: 1.5,
                  fontFamily: Font.mono,
                  fontFamilyFallback: Font.monoFallback,
                  color: palette.text,
                ),
              ),
            ),
        ],
      ),
    );
  }
}
