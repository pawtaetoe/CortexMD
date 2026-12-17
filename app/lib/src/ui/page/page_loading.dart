part of 'note_view.dart';

class _NoteColumn extends StatelessWidget {
  const _NoteColumn({required this.itemCount, required this.itemBuilder});

  final int itemCount;
  final IndexedWidgetBuilder itemBuilder;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final side = ((constraints.maxWidth - NoteWidth.of(context)) / 2).clamp(
          viewSide(context),
          double.infinity,
        );
        return ListView.builder(
          padding: EdgeInsets.fromLTRB(side, pageTopRoom, side, viewBottomRoom),
          itemCount: itemCount,
          itemBuilder: itemBuilder,
        );
      },
    );
  }
}

// The title of a page still loading.
class _Title extends StatelessWidget {
  const _Title(this.title);

  final String title;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final shown = title.isEmpty ? 'Untitled' : title;
    final style = TextStyle(
      fontSize: Font.title,
      fontWeight: FontWeight.w600,
      height: 1.2,
      letterSpacing: -0.6,
      color: title.isEmpty ? palette.faint : palette.text,
    );
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.xl),
      child: Semantics(header: true, child: Text(shown, style: style)),
    );
  }
}

// The title, then static bars where the text will be (no pulse).
class _PageSkeleton extends StatelessWidget {
  const _PageSkeleton({required this.title});

  final String title;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    const widths = [1.0, 0.92, 0.97, 0.6];
    return Semantics(
      label: 'Loading $title',
      child: _NoteColumn(
        itemCount: widths.length + 1,
        itemBuilder: (context, index) => index == 0
            ? _Title(title)
            : Padding(
                padding: const EdgeInsets.symmetric(vertical: Space.tight),
                child: FractionallySizedBox(
                  alignment: Alignment.centerLeft,
                  widthFactor: widths[index - 1],
                  child: Container(
                    // A line of text's height.
                    height: Font.ui,
                    decoration: BoxDecoration(
                      color: palette.codeFill,
                      borderRadius: BorderRadius.circular(Space.radiusSm),
                    ),
                  ),
                ),
              ),
      ),
    );
  }
}

class _PageFailed extends StatelessWidget {
  const _PageFailed({required this.title, required this.words, required this.onRetry});

  final String title;
  final String words;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return _NoteColumn(
      itemCount: 2,
      itemBuilder: (context, index) => index == 0
          ? _Title(title)
          : Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  'Couldn’t open this page. $words',
                  style: TextStyle(fontSize: Font.body, color: palette.error),
                ),
                const SizedBox(height: Space.sm),
                Pressable(
                  onPressed: onRetry,
                  child: Text(
                    'Try again',
                    style: TextStyle(fontSize: Font.ui, color: palette.link),
                  ),
                ),
              ],
            ),
    );
  }
}
