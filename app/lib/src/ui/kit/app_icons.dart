// Every icon the app draws, named by what it means.
// - Only this file names an icon set.
// - Entries grouped under one comment share a Material glyph; they may differ.
import 'package:flutter/material.dart';

abstract final class AppIcons {
  static const IconData addComment = Icons.add_comment_outlined;
  static const IconData addToDictionary = Icons.library_add_outlined;
  static const IconData attachment = Icons.attach_file;
  static const IconData back = Icons.arrow_back;
  static const IconData blockBulletList = Icons.format_list_bulleted;
  static const IconData blockDivider = Icons.horizontal_rule;
  static const IconData blockEmbed = Icons.chrome_reader_mode_outlined;
  static const IconData blockHeading = Icons.title;
  static const IconData blockNumberedList = Icons.format_list_numbered;
  static const IconData blockQuote = Icons.format_quote;
  static const IconData boardView = Icons.view_kanban_outlined;
  static const IconData bold = Icons.format_bold;
  static const IconData calendar = Icons.calendar_month_outlined;
  static const IconData calendarCurrent = Icons.calendar_month;
  static const IconData calloutTip = Icons.lightbulb_outline;
  static const IconData calloutWarning = Icons.warning_amber_outlined;
  static const IconData capture = Icons.edit_note;
  static const IconData changes = Icons.update;
  static const IconData checkboxOff = Icons.check_box_outline_blank;
  static const IconData clearContents = Icons.format_clear;
  static const IconData collapse = Icons.unfold_less;
  static const IconData colourDot = Icons.circle;
  static const IconData comments = Icons.mode_comment_outlined;
  static const IconData commit = Icons.commit;
  static const IconData copy = Icons.content_copy_outlined;
  static const IconData copyAsText = Icons.content_copy;
  static const IconData cut = Icons.content_cut;
  static const IconData date = Icons.calendar_today_outlined;
  static const IconData defaultBranch = Icons.star_outline;
  static const IconData diffRemoved = Icons.remove;
  static const IconData documentView = Icons.article_outlined;
  static const IconData download = Icons.download_outlined;
  static const IconData dragHandle = Icons.drag_indicator;
  static const IconData duplicate = Icons.copy_all_outlined;
  static const IconData embedLoop = Icons.loop;
  static const IconData embedTooDeep = Icons.layers_outlined;
  static const IconData fileAdded = Icons.add_circle_outline;
  static const IconData fileRemoved = Icons.remove_circle_outline;
  static const IconData fileRenamed = Icons.drive_file_rename_outline;
  static const IconData foldCaretRtl = Icons.arrow_left;
  static const IconData folder = Icons.folder_outlined;
  static const IconData folderOpen = Icons.folder_open_outlined;
  static const IconData galleryView = Icons.grid_view;
  static const IconData hideKeyboard = Icons.keyboard_hide_outlined;
  static const IconData hideSecret = Icons.visibility_off_outlined;
  static const IconData image = Icons.image_outlined;
  static const IconData insertColumnLeft = Icons.west;
  static const IconData insertColumnRight = Icons.east;
  static const IconData insertRowAbove = Icons.north;
  static const IconData insertRowBelow = Icons.south;
  static const IconData italic = Icons.format_italic;
  static const IconData linkedPage = Icons.north_east;
  static const IconData listView = Icons.view_list_outlined;
  static const IconData math = Icons.functions;
  static const IconData merge = Icons.merge;
  static const IconData missingLink = Icons.link_off;
  static const IconData missingSection = Icons.short_text;
  static const IconData more = Icons.more_horiz;
  static const IconData move = Icons.drive_file_move_outline;
  static const IconData newTabPage = Icons.tab_outlined;
  static const IconData offline = Icons.cloud_off_outlined;
  static const IconData pageIcon = Icons.sentiment_satisfied_alt_outlined;
  static const IconData pagesCurrent = Icons.description;
  static const IconData paste = Icons.content_paste;
  static const IconData pendingUpload = Icons.cloud_upload_outlined;
  static const IconData picked = Icons.check_box;
  static const IconData pinned = Icons.push_pin_outlined;
  static const IconData preRelease = Icons.science_outlined;
  static const IconData previous = Icons.chevron_left;
  static const IconData priorityHigh = Icons.keyboard_arrow_up;
  static const IconData priorityHighest = Icons.keyboard_double_arrow_up;
  static const IconData priorityLow = Icons.keyboard_arrow_down;
  static const IconData priorityLowest = Icons.keyboard_double_arrow_down;
  static const IconData priorityMedium = Icons.drag_handle;
  static const IconData propertyMultiSelect = Icons.checklist;
  static const IconData propertyNumber = Icons.tag;
  static const IconData propertySelect = Icons.arrow_drop_down_circle_outlined;
  static const IconData publicLink = Icons.public;
  static const IconData radioOff = Icons.radio_button_unchecked;
  static const IconData redo = Icons.redo;
  static const IconData repoAdmin = Icons.admin_panel_settings_outlined;
  static const IconData repoDeployKeys = Icons.vpn_key_outlined;
  static const IconData repoRulesets = Icons.rule;
  static const IconData repoSecrets = Icons.key_outlined;
  static const IconData repoSettings = Icons.tune;
  static const IconData repoVariables = Icons.data_object;
  static const IconData repoWebhooks = Icons.webhook;
  static const IconData runLog = Icons.receipt_long_outlined;
  static const IconData runStopped = Icons.block;
  static const IconData running = Icons.timelapse;
  static const IconData runs = Icons.play_circle_outline;
  static const IconData search = Icons.search;
  static const IconData settings = Icons.settings_outlined;
  static const IconData settingsCurrent = Icons.settings;
  static const IconData share = Icons.ios_share;
  static const IconData shared = Icons.people_outline;
  static const IconData showSecret = Icons.visibility_outlined;
  static const IconData sidebarHide = Icons.menu_open;
  static const IconData sidebarShow = Icons.menu;
  static const IconData strikethrough = Icons.format_strikethrough;
  static const IconData syncing = Icons.sync;
  static const IconData tasksCurrent = Icons.check_circle;
  static const IconData themeDark = Icons.dark_mode_outlined;
  static const IconData themeLight = Icons.light_mode_outlined;
  static const IconData thisDevice = Icons.computer_outlined;
  static const IconData time = Icons.schedule;
  static const IconData today = Icons.today_outlined;
  static const IconData topLevel = Icons.vertical_align_top;
  static const IconData turnInto = Icons.swap_horiz;
  static const IconData underline = Icons.format_underlined;
  static const IconData undo = Icons.undo;
  static const IconData unlocked = Icons.lock_open_outlined;
  static const IconData waiting = Icons.hourglass_empty;
  static const IconData warning = Icons.warning_amber_rounded;

  // Shared glyph: account_tree_outlined.
  static const IconData blockDiagram = Icons.account_tree_outlined;
  static const IconData gitBranch = Icons.account_tree_outlined;
  static const IconData submodule = Icons.account_tree_outlined;

  // Shared glyph: add.
  static const IconData add = Icons.add;
  static const IconData diffAdded = Icons.add;
  static const IconData newPage = Icons.add;

  // Shared glyph: adjust.
  static const IconData emptyList = Icons.adjust;
  static const IconData issues = Icons.adjust;
  static const IconData status = Icons.adjust;

  // Shared glyph: arrow_downward.
  static const IconData moveDown = Icons.arrow_downward;
  static const IconData sortDescending = Icons.arrow_downward;

  // Shared glyph: arrow_right.
  static const IconData blockToggle = Icons.arrow_right;
  static const IconData foldCaret = Icons.arrow_right;

  // Shared glyph: arrow_upward.
  static const IconData moveUp = Icons.arrow_upward;
  static const IconData sortAscending = Icons.arrow_upward;

  // Shared glyph: call_split.
  static const IconData conflictCopy = Icons.call_split;
  static const IconData pullRequest = Icons.call_split;

  // Shared glyph: cancel_outlined.
  static const IconData failed = Icons.cancel_outlined;
  static const IconData pullClosed = Icons.cancel_outlined;

  // Shared glyph: check.
  static const IconData approved = Icons.check;
  static const IconData chosen = Icons.check;
  static const IconData synced = Icons.check;

  // Shared glyph: check_box_outlined.
  static const IconData blockTodoList = Icons.check_box_outlined;
  static const IconData checkboxOn = Icons.check_box_outlined;
  static const IconData propertyCheckbox = Icons.check_box_outlined;

  // Shared glyph: check_circle_outline.
  static const IconData issueClosed = Icons.check_circle_outline;
  static const IconData newTask = Icons.check_circle_outline;
  static const IconData success = Icons.check_circle_outline;
  static const IconData tasks = Icons.check_circle_outline;

  // Shared glyph: chevron_right.
  static const IconData collapsed = Icons.chevron_right;
  static const IconData next = Icons.chevron_right;
  static const IconData openRow = Icons.chevron_right;

  // Shared glyph: close.
  static const IconData close = Icons.close;
  static const IconData remove = Icons.close;

  // Shared glyph: code.
  static const IconData blockCode = Icons.code;
  static const IconData githubCode = Icons.code;
  static const IconData inlineCode = Icons.code;

  // Shared glyph: copy_outlined.
  static const IconData duplicateView = Icons.copy_outlined;
  static const IconData fileCopied = Icons.copy_outlined;

  // Shared glyph: delete_outline.
  static const IconData bin = Icons.delete_outline;
  static const IconData delete = Icons.delete_outline;

  // Shared glyph: description_outlined.
  static const IconData page = Icons.description_outlined;
  static const IconData pages = Icons.description_outlined;
  static const IconData repoFile = Icons.description_outlined;
  static const IconData template = Icons.description_outlined;

  // Shared glyph: edit_outlined.
  static const IconData draft = Icons.edit_outlined;
  static const IconData edit = Icons.edit_outlined;
  static const IconData rename = Icons.edit_outlined;

  // Shared glyph: error_outline.
  static const IconData calloutError = Icons.error_outline;
  static const IconData changesRequested = Icons.error_outline;
  static const IconData error = Icons.error_outline;

  // Shared glyph: event_outlined.
  static const IconData blockDate = Icons.event_outlined;
  static const IconData dueDate = Icons.event_outlined;
  static const IconData newEvent = Icons.event_outlined;

  // Shared glyph: expand_more.
  static const IconData dropdown = Icons.expand_more;
  static const IconData expanded = Icons.expand_more;

  // Shared glyph: group_outlined.
  static const IconData collaborators = Icons.group_outlined;
  static const IconData sharedCalendar = Icons.group_outlined;
  static const IconData space = Icons.group_outlined;

  // Shared glyph: history.
  static const IconData history = Icons.history;
  static const IconData outdated = Icons.history;
  static const IconData recent = Icons.history;

  // Shared glyph: info_outline.
  static const IconData blockCallout = Icons.info_outline;
  static const IconData calloutNote = Icons.info_outline;
  static const IconData info = Icons.info_outline;

  // Shared glyph: link.
  static const IconData link = Icons.link;
  static const IconData linkPage = Icons.link;
  static const IconData propertyUrl = Icons.link;
  static const IconData symlink = Icons.link;

  // Shared glyph: lock_outline.
  static const IconData locked = Icons.lock_outline;
  static const IconData noAccess = Icons.lock_outline;
  static const IconData privateRepo = Icons.lock_outline;
  static const IconData protectedBranch = Icons.lock_outline;

  // Shared glyph: note_add_outlined.
  static const IconData newFromTemplate = Icons.note_add_outlined;
  static const IconData newSubPage = Icons.note_add_outlined;
  static const IconData turnIntoPage = Icons.note_add_outlined;

  // Shared glyph: notes.
  static const IconData blockText = Icons.notes;
  static const IconData propertyText = Icons.notes;

  // Shared glyph: radio_button_checked.
  static const IconData issueOpen = Icons.radio_button_checked;
  static const IconData radioOn = Icons.radio_button_checked;

  // Shared glyph: sell_outlined.
  static const IconData releaseTag = Icons.sell_outlined;
  static const IconData tag = Icons.sell_outlined;

  // Shared glyph: swap_vert.
  static const IconData aheadBehind = Icons.swap_vert;
  static const IconData command = Icons.swap_vert;

  // Shared glyph: table_chart_outlined.
  static const IconData blockTable = Icons.table_chart_outlined;
  static const IconData tableView = Icons.table_chart_outlined;

  // Shared glyph: unfold_more.
  static const IconData expand = Icons.unfold_more;
  static const IconData switcher = Icons.unfold_more;
}
