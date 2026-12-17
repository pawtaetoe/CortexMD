// Relation properties (docs/01 §1, Relations): a property whose value is `[[links]]` names
// pages. "Link a page" adds one chosen in the page picker; the value stays plain frontmatter,
// one `[[link]]`, or a list of them once there are more.
import 'package:flutter/widgets.dart';

import '../../folder/folder_rows.dart';
import '../../rust/api/saved_views.dart';
import '../../state/folder_state.dart';
import '../../state/notices.dart';
import '../../state/page_actions.dart';
import '../../state/page_paths.dart';
import '../../state/workspace.dart';
import '../page/page_picker.dart';
import 'property_value.dart';

typedef LinkPage = Future<void> Function(FolderRow row, String key);
typedef AddPage = Future<void> Function(Map<String, Object?> properties);

// What a folder view's cells and cards do beyond the view: open a page, link one, add one,
// and say what was deleted.
@immutable
class FolderLinks {
  const FolderLinks({
    required this.openPage,
    required this.linkPage,
    this.addPage,
    this.editable = true,
    this.notices,
  });

  // Asks for a page on `row`'s side and adds it to `key` of `row`, written through `folder`.
  // Adding a sub-page is offered where the page's side can be written.
  factory FolderLinks.of(BuildContext context, Workspace workspace, FolderState folder) =>
      FolderLinks(
        openPage: workspace.openPage,
        notices: workspace.notices,
        addPage: workspace.writable(folder.path)
            ? (properties) => workspace.newSubPage(folder.path, properties: properties)
            : null,
        editable: workspace.writable(folder.path) && workspace.readOnlyReason(folder.path) == null,
        linkPage: (row, key) async {
          final picked = await showPagePicker(
            context,
            workspace,
            heading: 'Link a page to ${columnLabel(key)} of “${row.title}”',
            action: 'Link',
            allowed: (path) => sideOf(path) == sideOf(row.path) && path != row.path,
          );
          final path = picked?.path;
          if (picked == null || path == null) return;
          await link(folder, row, key, RelatedPage(path: path, title: picked.title));
        },
      );

  final OpenPage openPage;
  final LinkPage linkPage;
  // Adds a sub-page with these properties; null where pages can't be added.
  final AddPage? addPage;
  // Whether the pages can be changed here: false where the page is read-only or locked.
  final bool editable;
  // Where deleting a property says so, with Undo.
  final Notices? notices;

  void openRow(FolderRow row) => openPage(row.path, row.title);
}

// `[[slug]]` for the page at `path`, as a link from its own side names it.
String linkTo(String path) => '[[${plainPath(path).replaceFirst(RegExp(r'\.md$'), '')}]]';

// The links `key` of `row` holds as written, in order, when it is a relation.
List<String> _links(FolderRow row, String key) {
  if (!row.relations.containsKey(key)) return const [];
  return switch (row.properties[key]) {
    final String link => [link],
    final List<Object?> links => [
      for (final link in links)
        if (link is String) link,
    ],
    _ => const [],
  };
}

// One link alone, a list of more, nothing when none are left.
Object? _value(List<String> links) => switch (links.length) {
  0 => null,
  1 => links.single,
  _ => links,
};

Future<void> link(FolderState folder, FolderRow row, String key, RelatedPage page) {
  final links = _links(row, key);
  final added = linkTo(page.path!);
  if (links.contains(added)) return Future.value();
  final pages = [...?row.relations[key], page];
  return folder.edit(row, key, _value([...links, added]), related: pages);
}

// Takes the `at`th page out of `key` of `row`.
Future<void> unlink(FolderState folder, FolderRow row, String key, int at) {
  final links = [..._links(row, key)]..removeAt(at);
  final pages = [...?row.relations[key]]..removeAt(at);
  return folder.edit(row, key, _value(links), related: pages.isEmpty ? null : pages);
}
