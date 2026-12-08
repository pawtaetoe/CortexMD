// The phone's bottom bar (docs/03 §5, Phone Layout): Pages, Search, Calendar, Issues and
// Settings. Each view keeps its own tab underneath, so going to the Calendar and back finds
// the page as it was left; Search is the palette, shown full screen.
import 'package:flutter/foundation.dart';

import 'palette_state.dart';
import 'tabs_state.dart';

enum Destination {
  pages('Pages'),
  search('Search'),
  calendar('Calendar'),
  issues('Issues'),
  settings('Settings');

  const Destination(this.label);

  final String label;
}

// Where a tab's view belongs: the Calendar, Issues and Settings have their own; pages, the
// Bin, spaces' changes and repository admin are under Pages.
Destination destinationOf(TabTarget target) => switch (target) {
  CalendarTarget() => Destination.calendar,
  IssuesTarget() => Destination.issues,
  SettingsTarget() => Destination.settings,
  _ => Destination.pages,
};

class PhoneNav {
  PhoneNav(this._tabs, this._palette) {
    _tabs.current.addListener(_follow);
    _tabs.activeId.addListener(_follow);
    _palette.open.addListener(_follow);
    _follow();
  }

  final TabsState _tabs;
  final PaletteState _palette;
  final current = ValueNotifier<Destination>(Destination.pages);
  // Whether the phone layout shows, so pages open under Pages.
  var shown = false;
  // The tab Pages last showed.
  int? _pagesTab;

  void _follow() {
    // From the active tab itself, as the active id and the current view change one by one.
    final active = _tabs.tabs.value.where((tab) => tab.id == _tabs.activeId.value).firstOrNull;
    if (active != null && destinationOf(active.target.value) == Destination.pages) {
      _pagesTab = active.id;
    }
    final view = destinationOf(_tabs.current.value);
    current.value = _palette.open.value ? Destination.search : view;
  }

  void go(Destination to) {
    if (to == Destination.search) {
      _palette.show();
      return;
    }
    _palette.hide();
    switch (to) {
      case Destination.pages:
        _toPages();
      case Destination.calendar:
        _tabs.openView(const CalendarTarget());
      case Destination.issues:
        _tabs.openView(const IssuesTarget());
      case Destination.settings:
        _tabs.openView(const SettingsTarget());
      case Destination.search:
    }
  }

  // A page opening on a phone goes under Pages, never over the Calendar's tab.
  void beforePageOpens() {
    if (shown && destinationOf(_tabs.current.value) != Destination.pages) _toPages();
  }

  void _toPages() {
    if (destinationOf(_tabs.current.value) == Destination.pages) return;
    final kept = _tabs.tabs.value.where((tab) => tab.id == _pagesTab).firstOrNull;
    if (kept != null && destinationOf(kept.target.value) == Destination.pages) {
      _tabs.select(kept.id);
    } else {
      _tabs.open(const NewTabTarget());
    }
  }

  void dispose() {
    _tabs.current.removeListener(_follow);
    _tabs.activeId.removeListener(_follow);
    _palette.open.removeListener(_follow);
    current.dispose();
  }
}
