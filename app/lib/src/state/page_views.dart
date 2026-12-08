// Which view each page shows: its document, or its sub-pages as a Table or a Kanban board
// (docs/03 §4 item 3). Kept per vault on the device, never in the file; it follows moves.
import '../core/device_store.dart';
import 'kept_per_page.dart';

enum PageMode { document, table, kanban }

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
