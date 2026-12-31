// Someone else is editing a space page (docs/06 §8, Presence): their disc after its
// title in the tree, its words the tooltip and read out with the title, and the same words
// in the open page's header, or on a phone, a line under its title. Each fades in as they come; each listens to its page alone.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../rust/api/spaces.dart';
import '../state/presence_state.dart';
import 'kit/hands.dart';
import 'kit/motion.dart';
import 'kit/selector.dart';
import 'kit/tokens.dart';

typedef Editing = ValueListenable<Map<String, List<PageEditor>>>;

// The header's words truncate past this, so the trail keeps its room.
const _noteWidth = 260.0;

// The tree row's dot, listening to its own page's editors.
class EditorsDotFor extends StatelessWidget {
  const EditorsDotFor({super.key, required this.editing, required this.path});

  final Editing editing;
  final String path;

  @override
  Widget build(BuildContext context) =>
      ValueSelector<Map<String, List<PageEditor>>, List<PageEditor>?>(
        listenable: editing,
        select: (editing) => editing[path],
        builder: (context, editors, _) =>
            editors == null ? const SizedBox.shrink() : EditorsDot(editors: editors),
      );
}

// Public so render-scope tests can count its builds.
class EditorsDot extends StatelessWidget {
  const EditorsDot({super.key, required this.editors});

  final List<PageEditor> editors;

  @override
  Widget build(BuildContext context) {
    final words = editingWords(editors);
    return Semantics(
      label: ', $words',
      child: Tooltip(
        message: words,
        excludeFromSemantics: true,
        child: Padding(
          padding: const EdgeInsets.only(left: Space.tight),
          child: _FadeIn(child: _Editor(editors: editors)),
        ),
      ),
    );
  }
}

// The open page's words: in the header beside its menu, or, as a line, under a phone's
// title, where it keeps its height with no one editing so the bar never moves as they come.
class EditorsNote extends StatelessWidget {
  const EditorsNote({super.key, required this.editing, required this.path, this.asLine = false});

  final Editing editing;
  final String path;
  final bool asLine;

  @override
  Widget build(BuildContext context) =>
      ValueSelector<Map<String, List<PageEditor>>, List<PageEditor>?>(
        listenable: editing,
        select: (editing) => editing[path],
        builder: (context, editors, _) {
          if (editors == null && !asLine) return const SizedBox.shrink();
          final palette = Palette.of(context);
          final words = Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              // No one's disc, but its room, while the line is empty.
              Visibility.maintain(
                visible: editors != null,
                child: _Editor(editors: editors),
              ),
              const SizedBox(width: 6),
              Flexible(
                child: Text(
                  // A no-break space holds the line's height while it is empty.
                  editors == null ? ' ' : editingWords(editors),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: asLine ? Font.small : Font.ui, color: palette.muted),
                ),
              ),
            ],
          );
          if (asLine) {
            return AnimatedOpacity(
              opacity: editors == null ? 0 : 1,
              duration: Motion.reduced(context) ? Duration.zero : Motion.view,
              curve: Motion.curve,
              child: ExcludeSemantics(
                excluding: editors == null,
                child: Semantics(liveRegion: true, child: words),
              ),
            );
          }
          return Semantics(
            liveRegion: true,
            child: _FadeIn(
              child: Container(
                constraints: const BoxConstraints(maxWidth: _noteWidth),
                padding: const EdgeInsets.only(left: Space.sm),
                child: words,
              ),
            ),
          );
        },
      );
}

// Tells the space's other members this page is being edited while focus is inside it, and
// stops when focus leaves or the page closes. A page that can't be changed says nothing.
class EditingReport extends StatefulWidget {
  const EditingReport({super.key, required this.presence, required this.path, required this.child});

  final PresenceState presence;
  final String path;
  final Widget child;

  @override
  State<EditingReport> createState() => _EditingReportState();
}

class _EditingReportState extends State<EditingReport> {
  @override
  void dispose() {
    widget.presence.leftEditing(widget.path);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onFocusChange: (inside) => inside
        ? widget.presence.editingHere(widget.path)
        : widget.presence.leftEditing(widget.path),
    child: widget.child,
  );
}

// The first editor's disc; the words beside it name them all.
class _Editor extends StatelessWidget {
  const _Editor({required this.editors});

  final List<PageEditor>? editors;

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
    child: DefaultTextStyle.merge(
      style: const TextStyle(fontSize: Font.small),
      child: PersonMark(name: editors?.first.name ?? ''),
    ),
  );
}

class _FadeIn extends StatelessWidget {
  const _FadeIn({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
    tween: Tween(begin: 0, end: 1),
    duration: Motion.reduced(context) ? Duration.zero : Motion.view,
    curve: Motion.curve,
    child: child,
    builder: (context, opacity, child) => Opacity(opacity: opacity, child: child),
  );
}
