// How each page shows: its document, or its sub-pages as a Table, a Kanban board, a Gallery,
// a List or a Calendar (docs/03 §4 item 3), and which of its saved views is open. Kept per
// vault on the device, never in the file; both follow moves.
import '../core/device_store.dart';
import 'kept_per_page.dart';

enum PageMode { document, table, kanban, gallery, list, calendar }

class PageViews extends KeptPerPage<PageMode> {
  PageViews(DeviceStore store)
    : super(
        store,
        'views',
        none: PageMode.document,
        encode: (view) => view.name,
        decode: (kept) => PageMode.values.where((view) => view.name == kept).firstOrNull,
      );
}

// The name of the saved view each page last showed; '' for its first.
class OpenViews extends KeptPerPage<String> {
  OpenViews(DeviceStore store)
    : super(
        store,
        'openViews',
        none: '',
        encode: (name) => name,
        decode: (kept) => kept is String ? kept : null,
      );
}
