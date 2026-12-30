// One hunk of a prose line diff in the body font: removed lines struck, added lines underlined,
// each with a − or + icon in its margin. `spoken` names each side for screen readers ("On the page
// now:", "Your copy:"), so a side doesn't hang on its colour or icon.
import 'package:flutter/material.dart';

import '../rust/api/spaces.dart';
import 'kit/app_icons.dart';
import 'kit/tokens.dart';

const _plainSpoken = {'removed': 'Removed:', 'added': 'Added:'};

class DiffHunk extends StatelessWidget {
  const DiffHunk({super.key, required this.lines, this.spoken = _plainSpoken});

  final List<DiffLine> lines;
  // Words read before a changed line, by its kind.
  final Map<String, String> spoken;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final words = TextStyle(fontSize: Font.ui, height: 1.5, color: palette.text);
    return Container(
      margin: const EdgeInsets.only(top: Space.xs),
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(Space.radius),
        border: Border.all(color: palette.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final line in lines)
            Padding(
              padding: const EdgeInsets.fromLTRB(Space.xs, Space.xxs, Space.sm, Space.xxs),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  SizedBox(
                    width: 20,
                    height: Font.ui * 1.5,
                    child: switch (line.kind) {
                      'added' => Icon(AppIcons.diffAdded, size: 14, color: palette.text),
                      'removed' => Icon(AppIcons.diffRemoved, size: 14, color: palette.muted),
                      _ => null,
                    },
                  ),
                  Expanded(
                    child: Text(
                      line.text,
                      semanticsLabel: spoken.containsKey(line.kind)
                          ? '${spoken[line.kind]} ${line.text}'
                          : null,
                      style: switch (line.kind) {
                        'added' => words.copyWith(decoration: TextDecoration.underline),
                        'removed' => words.copyWith(
                          color: palette.muted,
                          decoration: TextDecoration.lineThrough,
                        ),
                        _ => words,
                      },
                    ),
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}
