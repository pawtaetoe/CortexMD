// A page's saved views as the folder view edits them (docs/03 §4 item 3): the layouts, the
// filter conditions in plain words, and changed copies of a view. The file's form and every
// filter and sort run in vault-core.
import '../calendar/calendar_dates.dart';
import '../rust/api/saved_views.dart';
import '../state/page_views.dart';

// The folder layouts, as a saved view's file names them.
const layoutNames = {
  PageMode.table: 'table',
  PageMode.kanban: 'kanban',
  PageMode.gallery: 'gallery',
  PageMode.list: 'list',
  PageMode.calendar: 'calendar',
};

PageMode modeOf(String layout) =>
    layoutNames.entries.where((each) => each.value == layout).firstOrNull?.key ?? PageMode.table;

String pageViewName(PageMode view) => switch (view) {
  PageMode.document => 'Document',
  PageMode.table => 'Table',
  PageMode.kanban => 'Kanban',
  PageMode.gallery => 'Gallery',
  PageMode.list => 'List',
  PageMode.calendar => 'Calendar',
};

// A filter's conditions in the words the filter editor shows; `takes` what it compares
// with: text, a day or nothing.
enum Takes { text, day, nothing }

const conditions = [
  ('is', 'is', Takes.text),
  ('is not', 'is not', Takes.text),
  ('contains', 'contains', Takes.text),
  ('is empty', 'is empty', Takes.nothing),
  ('is not empty', 'is not empty', Takes.nothing),
  ('before', 'is before', Takes.day),
  ('after', 'is after', Takes.day),
  ('checked', 'is checked', Takes.nothing),
  ('unchecked', 'is not checked', Takes.nothing),
];

Takes takesOf(String condition) =>
    conditions.where((each) => each.$1 == condition).firstOrNull?.$3 ?? Takes.text;

String conditionLabel(String condition) =>
    conditions.where((each) => each.$1 == condition).firstOrNull?.$2 ?? condition;

// A filter still being written (no value yet, or half a day) keeps no rows out.
bool isComplete(FolderViewFilter filter) {
  final value = (filter.value ?? '').trim();
  return switch (takesOf(filter.condition)) {
    Takes.nothing => true,
    Takes.day => isDay(value),
    Takes.text => value.isNotEmpty,
  };
}

// The properties `view` shows, of the `known` ones: its own choice, or its layout's: every
// one in a table, date and tags on a card, status and date on a list line, none in a gallery
// or a calendar.
List<String> shownKeys(SavedFolderView view, List<String> known) {
  final chosen = view.shown;
  if (chosen != null) return chosen;
  return switch (modeOf(view.layout)) {
    PageMode.table || PageMode.document => known,
    PageMode.kanban => [
      for (final key in const ['date', 'tags'])
        if (known.contains(key)) key,
    ],
    PageMode.list => [
      for (final key in const ['status', 'date'])
        if (known.contains(key)) key,
    ],
    PageMode.gallery || PageMode.calendar => const [],
  };
}

// A view as it starts: `layout`, no filters or sorts, the layout's own properties.
SavedFolderView newView(String name, PageMode layout) => SavedFolderView(
  name: name,
  layout: layoutNames[layout] ?? 'table',
  filters: const [],
  sorts: const [],
);

// `name` numbered past the names `taken` has, any case: "Gallery", "Gallery 2", …
String freeName(String name, Iterable<String> taken) {
  final used = {for (final each in taken) each.trim().toLowerCase()};
  if (!used.contains(name.toLowerCase())) return name;
  for (var n = 2; ; n++) {
    final numbered = '$name $n';
    if (!used.contains(numbered.toLowerCase())) return numbered;
  }
}

extension SavedViewCopy on SavedFolderView {
  // The view in another layout. Its grouping goes when the calendar comes or goes, as it names
  // a date property there and a column or section elsewhere.
  SavedFolderView withLayout(String layout, {String? name}) => copyWith(
    name: name,
    layout: layout,
    group: (modeOf(layout) == PageMode.calendar) == (modeOf(this.layout) == PageMode.calendar)
        ? null
        : () => null,
  );

  SavedFolderView copyWith({
    String? name,
    String? layout,
    List<FolderViewFilter>? filters,
    List<FolderViewSort>? sorts,
    List<String>? Function()? shown,
    String? Function()? group,
  }) => SavedFolderView(
    name: name ?? this.name,
    layout: layout ?? this.layout,
    filters: filters ?? this.filters,
    sorts: sorts ?? this.sorts,
    shown: shown == null ? this.shown : shown(),
    group: group == null ? this.group : group(),
  );
}
