// Every icon the app draws, named by what it means.
// - Only this file names an icon set: Tabler Icons 3.28.1, outline (MIT).
// - Entries are const, so release builds keep only the glyphs used.
// - Each comment gives the glyph's upstream name.
import 'package:flutter/widgets.dart';

abstract final class AppIcons {
  // The bundled font, declared in pubspec.yaml, and its licence.
  static const String family = 'Tabler Icons';
  static const String licence = 'fonts/TablerIcons-LICENSE.txt';

  // plus
  static const IconData add = IconData(0xeb0b, fontFamily: family);
  // message-plus
  static const IconData addComment = IconData(0xec9a, fontFamily: family);
  // library-plus
  static const IconData addToDictionary = IconData(0xfd4b, fontFamily: family);
  // arrows-sort
  static const IconData aheadBehind = IconData(0xeb5a, fontFamily: family);
  // check
  static const IconData approved = IconData(0xea5e, fontFamily: family);
  // paperclip
  static const IconData attachment = IconData(0xeb02, fontFamily: family);
  // arrow-left
  static const IconData back = IconData(0xea19, fontFamily: family, matchTextDirection: true);
  // trash
  static const IconData bin = IconData(0xeb41, fontFamily: family);
  // list
  static const IconData blockBulletList = IconData(
    0xeb6b,
    fontFamily: family,
    matchTextDirection: true,
  );
  // info-circle
  static const IconData blockCallout = IconData(0xeac5, fontFamily: family);
  // code
  static const IconData blockCode = IconData(0xea77, fontFamily: family);
  // calendar-event
  static const IconData blockDate = IconData(0xea52, fontFamily: family);
  // sitemap
  static const IconData blockDiagram = IconData(0xeb9d, fontFamily: family);
  // minus
  static const IconData blockDivider = IconData(0xeaf2, fontFamily: family);
  // app-window
  static const IconData blockEmbed = IconData(0xefe6, fontFamily: family, matchTextDirection: true);
  // heading
  static const IconData blockHeading = IconData(0xee9b, fontFamily: family);
  // list-numbers
  static const IconData blockNumberedList = IconData(0xef11, fontFamily: family);
  // blockquote
  static const IconData blockQuote = IconData(0xee09, fontFamily: family);
  // table
  static const IconData blockTable = IconData(0xeba1, fontFamily: family);
  // align-left
  static const IconData blockText = IconData(0xea09, fontFamily: family);
  // square-check
  static const IconData blockTodoList = IconData(0xeb28, fontFamily: family);
  // caret-right
  static const IconData blockToggle = IconData(
    0xeb5f,
    fontFamily: family,
    matchTextDirection: true,
  );
  // layout-kanban
  static const IconData boardView = IconData(0xec3f, fontFamily: family);
  // bold
  static const IconData bold = IconData(0xeb7b, fontFamily: family);
  // calendar-month
  static const IconData calendar = IconData(0xfd2f, fontFamily: family);
  // calendar-month
  static const IconData calendarCurrent = IconData(0xfd2f, fontFamily: family);
  // alert-circle
  static const IconData calloutError = IconData(0xea05, fontFamily: family);
  // info-circle
  static const IconData calloutNote = IconData(0xeac5, fontFamily: family);
  // bulb
  static const IconData calloutTip = IconData(0xea51, fontFamily: family);
  // alert-triangle
  static const IconData calloutWarning = IconData(0xea06, fontFamily: family);
  // pencil-plus
  static const IconData capture = IconData(0xf1ec, fontFamily: family);
  // clock-edit
  static const IconData changes = IconData(0xf547, fontFamily: family);
  // alert-circle
  static const IconData changesRequested = IconData(0xea05, fontFamily: family);
  // square
  static const IconData checkboxOff = IconData(0xeb2c, fontFamily: family);
  // square-check
  static const IconData checkboxOn = IconData(0xeb28, fontFamily: family);
  // check
  static const IconData chosen = IconData(0xea5e, fontFamily: family);
  // clear-formatting
  static const IconData clearContents = IconData(0xebe5, fontFamily: family);
  // x
  static const IconData close = IconData(0xeb55, fontFamily: family);
  // users
  static const IconData collaborators = IconData(0xebf2, fontFamily: family);
  // arrows-minimize
  static const IconData collapse = IconData(0xea29, fontFamily: family);
  // chevron-right
  static const IconData collapsed = IconData(0xea61, fontFamily: family, matchTextDirection: true);
  // circle
  static const IconData colourDot = IconData(0xea6b, fontFamily: family);
  // arrows-sort
  static const IconData command = IconData(0xeb5a, fontFamily: family);
  // message
  static const IconData comments = IconData(0xeaef, fontFamily: family);
  // git-commit
  static const IconData commit = IconData(0xeab3, fontFamily: family);
  // arrows-split
  static const IconData conflictCopy = IconData(
    0xedb5,
    fontFamily: family,
    matchTextDirection: true,
  );
  // copy
  static const IconData copy = IconData(0xea7a, fontFamily: family);
  // clipboard-text
  static const IconData copyAsText = IconData(0xf089, fontFamily: family);
  // scissors
  static const IconData cut = IconData(0xeb1b, fontFamily: family);
  // calendar
  static const IconData date = IconData(0xea53, fontFamily: family);
  // star
  static const IconData defaultBranch = IconData(0xeb2e, fontFamily: family);
  // trash
  static const IconData delete = IconData(0xeb41, fontFamily: family);
  // plus
  static const IconData diffAdded = IconData(0xeb0b, fontFamily: family);
  // minus
  static const IconData diffRemoved = IconData(0xeaf2, fontFamily: family);
  // article
  static const IconData documentView = IconData(0xf1e2, fontFamily: family);
  // download
  static const IconData download = IconData(0xea96, fontFamily: family);
  // pencil
  static const IconData draft = IconData(0xeb04, fontFamily: family);
  // grip-vertical
  static const IconData dragHandle = IconData(0xec01, fontFamily: family);
  // chevron-down
  static const IconData dropdown = IconData(0xea5f, fontFamily: family);
  // calendar-event
  static const IconData dueDate = IconData(0xea52, fontFamily: family);
  // copy-plus
  static const IconData duplicate = IconData(0xfdae, fontFamily: family);
  // copy
  static const IconData duplicateView = IconData(0xea7a, fontFamily: family);
  // pencil
  static const IconData edit = IconData(0xeb04, fontFamily: family);
  // repeat
  static const IconData embedLoop = IconData(0xeb72, fontFamily: family);
  // stack-2
  static const IconData embedTooDeep = IconData(0xeef7, fontFamily: family);
  // alert-circle
  static const IconData error = IconData(0xea05, fontFamily: family);
  // selector
  static const IconData expand = IconData(0xeb1d, fontFamily: family);
  // chevron-down
  static const IconData expanded = IconData(0xea5f, fontFamily: family);
  // circle-x
  static const IconData failed = IconData(0xea6a, fontFamily: family);
  // circle-plus
  static const IconData fileAdded = IconData(0xea69, fontFamily: family);
  // copy
  static const IconData fileCopied = IconData(0xea7a, fontFamily: family);
  // circle-minus
  static const IconData fileRemoved = IconData(0xea68, fontFamily: family);
  // cursor-text
  static const IconData fileRenamed = IconData(0xee6d, fontFamily: family);
  // caret-right
  static const IconData foldCaret = IconData(0xeb5f, fontFamily: family, matchTextDirection: true);
  // caret-left
  static const IconData foldCaretRtl = IconData(
    0xeb5e,
    fontFamily: family,
    matchTextDirection: true,
  );
  // folder
  static const IconData folder = IconData(0xeaad, fontFamily: family);
  // folder-open
  static const IconData folderOpen = IconData(0xfaf7, fontFamily: family);
  // layout-grid
  static const IconData galleryView = IconData(0xedba, fontFamily: family);
  // git-branch
  static const IconData gitBranch = IconData(0xeab2, fontFamily: family);
  // code
  static const IconData githubCode = IconData(0xea77, fontFamily: family);
  // keyboard-hide
  static const IconData hideKeyboard = IconData(0xec7e, fontFamily: family);
  // eye-off
  static const IconData hideSecret = IconData(0xecf0, fontFamily: family);
  // history
  static const IconData history = IconData(0xebea, fontFamily: family);
  // photo
  static const IconData image = IconData(0xeb0a, fontFamily: family);
  // info-circle
  static const IconData info = IconData(0xeac5, fontFamily: family);
  // code
  static const IconData inlineCode = IconData(0xea77, fontFamily: family);
  // column-insert-left
  static const IconData insertColumnLeft = IconData(0xee44, fontFamily: family);
  // column-insert-right
  static const IconData insertColumnRight = IconData(0xee45, fontFamily: family);
  // row-insert-top
  static const IconData insertRowAbove = IconData(0xeed1, fontFamily: family);
  // row-insert-bottom
  static const IconData insertRowBelow = IconData(0xeed0, fontFamily: family);
  // circle-check
  static const IconData issueClosed = IconData(0xea67, fontFamily: family);
  // circle-dot
  static const IconData issueOpen = IconData(0xefb1, fontFamily: family);
  // circle-dot
  static const IconData issues = IconData(0xefb1, fontFamily: family);
  // italic
  static const IconData italic = IconData(0xeb93, fontFamily: family);
  // link
  static const IconData link = IconData(0xeade, fontFamily: family);
  // link
  static const IconData linkPage = IconData(0xeade, fontFamily: family);
  // arrow-up-right
  static const IconData linkedPage = IconData(0xea24, fontFamily: family);
  // layout-list
  static const IconData listView = IconData(0xec14, fontFamily: family, matchTextDirection: true);
  // lock
  static const IconData locked = IconData(0xeae2, fontFamily: family);
  // sum
  static const IconData math = IconData(0xeb73, fontFamily: family, matchTextDirection: true);
  // git-merge
  static const IconData merge = IconData(0xeab5, fontFamily: family);
  // link-off
  static const IconData missingLink = IconData(0xf402, fontFamily: family);
  // text-caption
  static const IconData missingSection = IconData(
    0xf4a4,
    fontFamily: family,
    matchTextDirection: true,
  );
  // dots
  static const IconData more = IconData(0xea95, fontFamily: family);
  // folder-symlink
  static const IconData move = IconData(0xf91b, fontFamily: family);
  // arrow-down
  static const IconData moveDown = IconData(0xea16, fontFamily: family);
  // arrow-left
  static const IconData moveLeft = IconData(0xea19, fontFamily: family);
  // arrow-right
  static const IconData moveRight = IconData(0xea1f, fontFamily: family);
  // arrow-up
  static const IconData moveUp = IconData(0xea25, fontFamily: family);
  // calendar-plus
  static const IconData newEvent = IconData(0xebba, fontFamily: family);
  // file-plus
  static const IconData newFile = IconData(0xeaa0, fontFamily: family);
  // file-plus
  static const IconData newFromTemplate = IconData(0xeaa0, fontFamily: family);
  // plus
  static const IconData newPage = IconData(0xeb0b, fontFamily: family);
  // file-plus
  static const IconData newSubPage = IconData(0xeaa0, fontFamily: family);
  // browser
  static const IconData newTabPage = IconData(0xebb7, fontFamily: family);
  // circle-check
  static const IconData newTask = IconData(0xea67, fontFamily: family);
  // chevron-right
  static const IconData next = IconData(0xea61, fontFamily: family, matchTextDirection: true);
  // lock
  static const IconData noAccess = IconData(0xeae2, fontFamily: family);
  // cloud-off
  static const IconData offline = IconData(0xed3e, fontFamily: family);
  // chevron-right
  static const IconData openRow = IconData(0xea61, fontFamily: family, matchTextDirection: true);
  // history
  static const IconData outdated = IconData(0xebea, fontFamily: family);
  // file-text
  static const IconData page = IconData(0xeaa2, fontFamily: family);
  // mood-smile
  static const IconData pageIcon = IconData(0xeaf7, fontFamily: family);
  // file-text
  static const IconData pages = IconData(0xeaa2, fontFamily: family);
  // file-text
  static const IconData pagesCurrent = IconData(0xeaa2, fontFamily: family);
  // clipboard
  static const IconData paste = IconData(0xea6f, fontFamily: family);
  // cloud-upload
  static const IconData pendingUpload = IconData(0xea75, fontFamily: family);
  // square-check
  static const IconData picked = IconData(0xeb28, fontFamily: family);
  // pin
  static const IconData pinned = IconData(0xec9c, fontFamily: family);
  // flask
  static const IconData preRelease = IconData(0xebd2, fontFamily: family);
  // chevron-left
  static const IconData previous = IconData(0xea60, fontFamily: family, matchTextDirection: true);
  // chevron-up
  static const IconData priorityHigh = IconData(0xea62, fontFamily: family);
  // chevrons-up
  static const IconData priorityHighest = IconData(0xea66, fontFamily: family);
  // chevron-down
  static const IconData priorityLow = IconData(0xea5f, fontFamily: family);
  // chevrons-down
  static const IconData priorityLowest = IconData(0xea63, fontFamily: family);
  // equal
  static const IconData priorityMedium = IconData(0xee87, fontFamily: family);
  // lock
  static const IconData privateRepo = IconData(0xeae2, fontFamily: family);
  // square-check
  static const IconData propertyCheckbox = IconData(0xeb28, fontFamily: family);
  // list-check
  static const IconData propertyMultiSelect = IconData(0xeb6a, fontFamily: family);
  // hash
  static const IconData propertyNumber = IconData(0xeabc, fontFamily: family);
  // circle-chevron-down
  static const IconData propertySelect = IconData(0xf622, fontFamily: family);
  // align-left
  static const IconData propertyText = IconData(0xea09, fontFamily: family);
  // link
  static const IconData propertyUrl = IconData(0xeade, fontFamily: family);
  // lock
  static const IconData protectedBranch = IconData(0xeae2, fontFamily: family);
  // world
  static const IconData publicLink = IconData(0xeb54, fontFamily: family);
  // git-pull-request-closed
  static const IconData pullClosed = IconData(0xef7f, fontFamily: family);
  // git-pull-request
  static const IconData pullRequest = IconData(
    0xeab6,
    fontFamily: family,
    matchTextDirection: true,
  );
  // circle
  static const IconData radioOff = IconData(0xea6b, fontFamily: family);
  // circle-dot
  static const IconData radioOn = IconData(0xefb1, fontFamily: family);
  // history
  static const IconData recent = IconData(0xebea, fontFamily: family);
  // arrow-forward-up
  static const IconData redo = IconData(0xeb78, fontFamily: family, matchTextDirection: true);
  // tag
  static const IconData releaseTag = IconData(0x10096, fontFamily: family);
  // x
  static const IconData remove = IconData(0xeb55, fontFamily: family);
  // pencil
  static const IconData rename = IconData(0xeb04, fontFamily: family);
  // user-shield
  static const IconData repoAdmin = IconData(0xf7d0, fontFamily: family);
  // key
  static const IconData repoDeployKeys = IconData(0xeac7, fontFamily: family);
  // file-text
  static const IconData repoFile = IconData(0xeaa2, fontFamily: family);
  // checkup-list
  static const IconData repoRulesets = IconData(0xef5a, fontFamily: family);
  // lock-password
  static const IconData repoSecrets = IconData(0xff9f, fontFamily: family);
  // adjustments-horizontal
  static const IconData repoSettings = IconData(0xec38, fontFamily: family);
  // braces
  static const IconData repoVariables = IconData(0xebcc, fontFamily: family);
  // webhook
  static const IconData repoWebhooks = IconData(0xf01e, fontFamily: family);
  // receipt
  static const IconData runLog = IconData(0xedfd, fontFamily: family);
  // ban
  static const IconData runStopped = IconData(0xea2e, fontFamily: family);
  // loader-2
  static const IconData running = IconData(0xf226, fontFamily: family);
  // player-play
  static const IconData runs = IconData(0xed46, fontFamily: family);
  // search
  static const IconData search = IconData(0xeb1c, fontFamily: family);
  // settings
  static const IconData settings = IconData(0xeb20, fontFamily: family);
  // settings
  static const IconData settingsCurrent = IconData(0xeb20, fontFamily: family);
  // user
  static const IconData settingsAccount = IconData(0xeb4d, fontFamily: family);
  // message
  static const IconData settingsAgents = IconData(0xeaef, fontFamily: family);
  // devices
  static const IconData settingsDevices = IconData(0xeb87, fontFamily: family);
  // brand-github
  static const IconData settingsGitHub = IconData(0xec1c, fontFamily: family);
  // file-import
  static const IconData settingsImport = IconData(0xedea, fontFamily: family);
  // palette
  static const IconData settingsLook = IconData(0xeb01, fontFamily: family);
  // users
  static const IconData settingsPeople = IconData(0xebf2, fontFamily: family);
  // pencil
  static const IconData settingsWriting = IconData(0xeb04, fontFamily: family);
  // share-2
  static const IconData share = IconData(0xf799, fontFamily: family);
  // users
  static const IconData shared = IconData(0xebf2, fontFamily: family);
  // users
  static const IconData sharedCalendar = IconData(0xebf2, fontFamily: family);
  // eye
  static const IconData showSecret = IconData(0xea9a, fontFamily: family);
  // layout-sidebar-left-collapse
  static const IconData sidebarHide = IconData(0xf004, fontFamily: family);
  // menu-2
  static const IconData sidebarShow = IconData(0xec42, fontFamily: family);
  // arrow-up
  static const IconData sortAscending = IconData(0xea25, fontFamily: family);
  // arrow-down
  static const IconData sortDescending = IconData(0xea16, fontFamily: family);
  // users
  static const IconData space = IconData(0xebf2, fontFamily: family);
  // circle-dot
  static const IconData status = IconData(0xefb1, fontFamily: family);
  // strikethrough
  static const IconData strikethrough = IconData(0xeb9e, fontFamily: family);
  // folder-code
  static const IconData submodule = IconData(0xf90f, fontFamily: family);
  // circle-check
  static const IconData success = IconData(0xea67, fontFamily: family);
  // selector
  static const IconData switcher = IconData(0xeb1d, fontFamily: family);
  // link
  static const IconData symlink = IconData(0xeade, fontFamily: family);
  // check
  static const IconData synced = IconData(0xea5e, fontFamily: family);
  // refresh
  static const IconData syncing = IconData(0xeb13, fontFamily: family);
  // table
  static const IconData tableView = IconData(0xeba1, fontFamily: family);
  // tag
  static const IconData tag = IconData(0x10096, fontFamily: family);
  // circle-check
  static const IconData tasks = IconData(0xea67, fontFamily: family);
  // circle-check
  static const IconData tasksCurrent = IconData(0xea67, fontFamily: family);
  // file-text
  static const IconData template = IconData(0xeaa2, fontFamily: family);
  // moon
  static const IconData themeDark = IconData(0xeaf8, fontFamily: family);
  // sun
  static const IconData themeLight = IconData(0xeb30, fontFamily: family);
  // device-laptop
  static const IconData thisDevice = IconData(0xeb64, fontFamily: family);
  // clock
  static const IconData time = IconData(0xea70, fontFamily: family);
  // calendar-dot
  static const IconData today = IconData(0xfd3e, fontFamily: family);
  // arrow-bar-to-up
  static const IconData topLevel = IconData(0xec8b, fontFamily: family);
  // switch-horizontal
  static const IconData turnInto = IconData(0xeb31, fontFamily: family);
  // file-plus
  static const IconData turnIntoPage = IconData(0xeaa0, fontFamily: family);
  // underline
  static const IconData underline = IconData(0xeba2, fontFamily: family);
  // arrow-back-up
  static const IconData undo = IconData(0xeb77, fontFamily: family, matchTextDirection: true);
  // lock-open
  static const IconData unlocked = IconData(0xeae1, fontFamily: family);
  // hourglass-empty
  static const IconData waiting = IconData(0xf146, fontFamily: family);
  // alert-triangle
  static const IconData warning = IconData(0xea06, fontFamily: family);
}
