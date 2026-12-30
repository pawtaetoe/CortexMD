// The open page's trail in its header bar, left of History and ⋯ (docs/03 §4, Page Header;
// the React app's Breadcrumbs): its side while two or more show, the pages holding it, then
// the page itself, not a link. A crumb opens its page; a side or a folder with no page lists
// what is in it. A trail of more than four keeps the first and the last two, folding the
// rest into "…", which lists them. The chevron after a page lists the pages beside it, its
// own checked. It reads the trees only when they change, and rebuilds only when its trail
// does.
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../state/breadcrumbs.dart';
import '../../state/page_actions.dart';
import '../../state/page_paths.dart';
import '../../state/tabs_state.dart';
import '../../state/workspace.dart';
import '../keys.dart';
import '../kit/app_icons.dart';
import '../kit/popup.dart';
import '../kit/pressable.dart';
import '../kit/selector.dart';
import '../kit/tokens.dart';
import '../layout.dart';

// Crumbs shown in full; a longer trail keeps the first and the last two.
const _maxCrumbs = 4;

// A crumb's widest, so one long title leaves room for the rest.
const _crumbMax = 192.0;

// The crumbs, compared by value so an unchanged trail rebuilds nothing.
@immutable
class _Trail {
  const _Trail(this.crumbs);

  final List<Crumb> crumbs;

  @override
  bool operator ==(Object other) => other is _Trail && listEquals(other.crumbs, crumbs);

  @override
  int get hashCode => Object.hashAll(crumbs);
}

// The trail for `path` as the sidebar lists it now.
List<Crumb> crumbsOf(Workspace workspace, String path) {
  final sidebar = workspace.sidebar;
  final side = sideOf(path);
  final tree = sidebar.treeOf(side);
  if (tree == null) return const [];
  final sideName = sidebar.sections.value.length > 1 ? sidebar.section(side)?.name : null;
  return trailOf(tree, path, sideName: sideName);
}

class Breadcrumbs extends StatelessWidget {
  const Breadcrumbs({super.key, required this.workspace, required this.path});

  final Workspace workspace;
  final String path;

  @override
  Widget build(BuildContext context) => ValueSelector<int, _Trail>(
    listenable: workspace.sidebar.treesShown,
    select: (_) => _Trail(crumbsOf(workspace, path)),
    builder: (context, trail, _) => trail.crumbs.isEmpty
        ? const SizedBox.shrink()
        : BreadcrumbTrail(crumbs: trail.crumbs, onOpen: _open),
  );

  // The open page is already open here; any other opens where the click asked.
  void _open(CrumbPage page, OpenIn where) {
    if (page.path != path || where != OpenIn.here) {
      workspace.openPageIn(page.path, page.title, where);
    }
  }
}

// Opens a crumb's page where the click asked.
typedef CrumbOpener = void Function(CrumbPage page, OpenIn where);

// A phone's top bar keeps only the crumb before the page, then a slash; nothing at a lone
// side's top level.
class ParentCrumb extends StatelessWidget {
  const ParentCrumb({super.key, required this.workspace, required this.path});

  final Workspace workspace;
  final String path;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return ValueSelector<int, Crumb?>(
      listenable: workspace.sidebar.treesShown,
      select: (_) {
        final crumbs = crumbsOf(workspace, path);
        return crumbs.length < 2 ? null : crumbs[crumbs.length - 2];
      },
      builder: (context, parent, _) => parent == null
          ? const SizedBox.shrink()
          : Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Flexible(
                  child: _CrumbButton(
                    crumb: parent,
                    onOpen: (page, where) => workspace.openPageIn(page.path, page.title, where),
                    tall: true,
                  ),
                ),
                ExcludeSemantics(
                  child: Text(
                    ' / ',
                    style: TextStyle(fontSize: Font.ui, color: palette.faint),
                  ),
                ),
              ],
            ),
    );
  }
}

// The crumbs in a row; public so render-scope tests can count its rebuilds.
class BreadcrumbTrail extends StatelessWidget {
  const BreadcrumbTrail({super.key, required this.crumbs, required this.onOpen});

  final List<Crumb> crumbs;
  final CrumbOpener onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final folded = crumbs.length > _maxCrumbs
        ? crumbs.sublist(1, crumbs.length - 2)
        : const <Crumb>[];
    final shown = <Crumb?>[
      if (folded.isEmpty)
        ...crumbs
      else ...[
        crumbs.first,
        null,
        ...crumbs.sublist(crumbs.length - 2),
      ],
    ];
    return Semantics(
      label: 'Breadcrumb',
      container: true,
      explicitChildNodes: true,
      child: Tooltip(
        message: crumbs.map((crumb) => crumb.title).join(' / '),
        waitDuration: const Duration(milliseconds: 600),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            for (final (at, crumb) in shown.indexed) ...[
              if (at > 0)
                ExcludeSemantics(
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: Space.xxs),
                    child: Text(
                      '/',
                      style: TextStyle(fontSize: Font.ui - 1, color: palette.faint),
                    ),
                  ),
                ),
              if (crumb == null)
                _Folded(crumbs: folded, onOpen: onOpen)
              else ...[
                Flexible(
                  child: _CrumbButton(crumb: crumb, onOpen: onOpen),
                ),
                if (crumb.path != null && crumb.beside.isNotEmpty)
                  _BesideButton(crumb: crumb, onOpen: onOpen),
              ],
            ],
          ],
        ),
      ),
    );
  }
}

// The menu of `pages`, `checked` marked, each opening its page.
void _showPages(BuildContext button, List<CrumbPage> pages, String? checked, CrumbOpener onOpen) =>
    showMenuFrom(button, [
      for (final page in pages)
        MenuEntry(page.title, () => onOpen(page, clickIntent()), checked: page.path == checked),
    ]);

TextStyle _crumbStyle(Palette palette, {bool current = false}) =>
    TextStyle(fontSize: Font.ui - 1, color: current ? palette.text : palette.muted);

class _CrumbButton extends StatelessWidget {
  const _CrumbButton({required this.crumb, required this.onOpen, this.tall = false});

  final Crumb crumb;
  final CrumbOpener onOpen;
  // A finger's height, on a phone's top bar.
  final bool tall;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    final text = Text(
      crumb.title,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: _crumbStyle(palette, current: crumb.current),
    );
    if (crumb.current) {
      return Semantics(
        label: '${crumb.title}, this page',
        excludeSemantics: true,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: Space.xs),
          child: text,
        ),
      );
    }
    final path = crumb.path;
    return ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: _crumbMax),
      child: Builder(
        builder: (button) => Pressable(
          // A side or a folder with no page lists what is in it.
          onPressed: path != null
              ? () => onOpen((path: path, title: crumb.title), clickIntent())
              : () => _showPages(button, crumb.beside, crumb.checked, onOpen),
          onMiddleClick: path == null
              ? null
              : () => onOpen((path: path, title: crumb.title), clickIntent(middle: true)),
          label: path != null ? null : 'Show pages in ${crumb.title}',
          padding: EdgeInsets.symmetric(horizontal: Space.xs, vertical: tall ? 0 : Space.xxs),
          // A minimum, not padding, so large text isn't cut off by the bar.
          child: ConstrainedBox(
            constraints: BoxConstraints(minHeight: tall ? touchTarget : 0),
            child: Align(
              widthFactor: 1,
              heightFactor: 1,
              child: path != null ? text : ExcludeSemantics(child: text),
            ),
          ),
        ),
      ),
    );
  }
}

// The "…" standing for the folded crumbs, listing them.
class _Folded extends StatelessWidget {
  const _Folded({required this.crumbs, required this.onOpen});

  final List<Crumb> crumbs;
  final CrumbOpener onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Builder(
      builder: (button) => Pressable(
        onPressed: () => showMenuFrom(button, [
          for (final crumb in crumbs)
            MenuEntry(crumb.title, () {
              if (crumb.path case final path?) {
                onOpen((path: path, title: crumb.title), clickIntent());
              }
            }, enabled: crumb.path != null),
        ]),
        label: 'Show ${crumbs.map((crumb) => crumb.title).join(' / ')}',
        padding: const EdgeInsets.symmetric(horizontal: Space.xs, vertical: Space.xxs),
        child: ExcludeSemantics(child: Text('…', style: _crumbStyle(palette))),
      ),
    );
  }
}

// A small fixed-width chevron after a page's crumb, listing the pages beside it.
class _BesideButton extends StatelessWidget {
  const _BesideButton({required this.crumb, required this.onOpen});

  final Crumb crumb;
  final CrumbOpener onOpen;

  @override
  Widget build(BuildContext context) {
    final palette = Palette.of(context);
    return Builder(
      builder: (button) => Pressable(
        onPressed: () => _showPages(button, crumb.beside, crumb.checked, onOpen),
        label: 'Show pages next to ${crumb.title}',
        padding: const EdgeInsets.all(3),
        child: Icon(AppIcons.dropdown, size: 14, color: palette.faint),
      ),
    );
  }
}
