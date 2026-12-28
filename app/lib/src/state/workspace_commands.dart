part of 'workspace.dart';

// The palette's commands.
mixin _WorkspaceCommands on _WorkspaceCore, _WorkspacePages, _WorkspaceGitHub {
  @override
  List<PaletteCommand> _commands() {
    // The review checks are extensions on `Workspace`, which this mixin is only part of.
    final workspace = this as Workspace;
    final sections = sidebar.sections.value;
    final sides = sections.where((section) => section.id == 'server' || section.id == 'local');
    return [
      PaletteCommand(
        'new-page',
        'New page',
        newPage,
        keywords: const ['create', 'add'],
        keys: keyLabel('N'),
      ),
      // Nothing is made in a vault opened read-only.
      if (!vaultReadOnly.value) ...[
        if (addTask case final add?)
          PaletteCommand(
            'new-task',
            'New task',
            add,
            keywords: const ['todo', 'to-do', 'checklist', 'add', 'create'],
          ),
        if (addEvent case final add?)
          PaletteCommand(
            'new-event',
            'New event',
            add,
            keywords: const ['calendar', 'meeting', 'appointment', 'add', 'create'],
          ),
      ],
      PaletteCommand('today', 'Open Today', openToday, keywords: const ['daily', 'journal']),
      PaletteCommand(
        'calendar',
        'Open Calendar',
        () async => openCalendar(),
        keywords: const ['events', 'agenda', 'dates'],
      ),
      PaletteCommand(
        'tasks',
        'Open Tasks',
        () async => openTasks(),
        keywords: const ['todo', 'to-do', 'checklist', 'due'],
      ),
      if (nextArea case final next?)
        PaletteCommand(
          'next-area',
          'Go to next area',
          () async => next(),
          keywords: const ['keyboard', 'focus', 'sidebar', 'tabs', 'text', 'notice'],
          keys: 'F6',
        ),
      PaletteCommand('settings', 'Open Settings', () async => openSettings()),
      // GitHub's views show for the sections that link a repository.
      for (final (section, _) in links.linked)
        PaletteCommand(
          'issues-$section',
          'Open Issues: ${_sectionName(section)}',
          () async => openIssues(section),
          keywords: const ['github', 'board'],
        ),
      for (final (section, _) in links.linked) ...[
        PaletteCommand(
          'pulls-$section',
          'Open Pull requests: ${_sectionName(section)}',
          () async => openPulls(section),
          keywords: const ['github', 'pr', 'review', 'merge'],
        ),
        PaletteCommand(
          'code-$section',
          'Open Code: ${_sectionName(section)}',
          () async => openCode(section),
          keywords: const ['github', 'git', 'files', 'commits', 'branches', 'releases', 'tags'],
        ),
        PaletteCommand(
          'runs-$section',
          'Open CI runs: ${_sectionName(section)}',
          () async => openRuns(section),
          keywords: const ['github', 'actions', 'builds', 'workflows'],
        ),
      ],
      for (final repo in {for (final (_, repos) in links.linked) ...repos})
        PaletteCommand(
          'manage-$repo',
          'Manage repository $repo',
          () async => openAdmin(repo),
          keywords: const ['github', 'admin'],
        ),
      if (notionImportOffered)
        PaletteCommand(
          'notion-import',
          'Import from Notion…',
          importFromNotion,
          keywords: const ['zip', 'export'],
        ),
      PaletteCommand('bin', 'Open Bin', () async => openBin(), keywords: const ['trash']),
      if (tabs.currentPath.value != null)
        PaletteCommand('history', 'Open history', () async => openHistory()),
      if (tabs.currentPath.value case final open?
          when writable(open) && !isSharedRoot(open) && pickMoveTarget != null)
        PaletteCommand(
          'move',
          'Move page to…',
          () => pickMoveTarget!(open),
          keywords: const ['parent', 'nest', 'organize', 'organise'],
        ),
      // The open page's own actions, as its menu offers them.
      if (tabs.currentPath.value case final open?) ...[
        if (workspace.offersShare(open) && shareWith != null)
          PaletteCommand(
            'share',
            'Share…',
            () => shareWith!(open),
            keywords: const ['invite', 'link', 'public', 'people', 'collaborate'],
          ),
        if (writable(open) && !isSharedRoot(open)) ...[
          PaletteCommand(
            'rename',
            'Rename page',
            () => workspace.renamePage(open),
            keywords: const ['title', 'name'],
          ),
          PaletteCommand(
            'duplicate',
            'Duplicate page',
            () => workspace.duplicatePage(open),
            keywords: const ['copy'],
          ),
          PaletteCommand(
            'move-to-bin',
            'Move page to Bin',
            () => workspace.binPage(open),
            keywords: const ['delete', 'remove', 'trash'],
            hint: 'You can put it back from the Bin',
          ),
        ],
      ],
      for (final choice in const [ThemeChoice.light, ThemeChoice.dark])
        if (appearance.theme.value != choice)
          PaletteCommand(
            'theme-${choice.name}',
            'Use ${choice.name} theme',
            () async => appearance.setTheme(choice),
            keywords: const ['appearance', 'colours', 'colors', 'mode', 'look'],
          ),
      if (tabs.currentPath.value case final open? when workspace.canRequestReview(open))
        for (final mode in ReviewMode.values)
          PaletteCommand(
            'review-${mode.value}',
            'Request agent review: ${mode.label.toLowerCase()}',
            () => workspace.requestAgentReview(open, mode),
            keywords: mode.keywords,
            hint: mode.hint,
          ),
      // The open page's other views, as its menu offers them.
      if (tabs.currentPath.value case final open?)
        for (final mode in PageMode.values)
          if (mode != views.of(open).value)
            PaletteCommand(
              'view-${mode.name}',
              'Show as ${pageViewName(mode).toLowerCase()}',
              () async => views.set(open, mode),
              keywords: const [
                'view',
                'table',
                'kanban',
                'board',
                'gallery',
                'list',
                'calendar',
                'database',
              ],
              hint: _viewHints[mode]!,
            ),
      if (sides.length > 1)
        for (final section in sides)
          PaletteCommand(
            'side-${section.id}',
            'Switch to ${section.name}',
            () async => sidebar.showOnly(section.id),
            keywords: const ['side'],
          ),
      // A computer's only: a phone's vault is the app's own folder.
      if (chooseVaultFolder case final choose?)
        PaletteCommand(
          'open-vault',
          'Open notes folder…',
          choose,
          keywords: const ['vault', 'notes', 'folder', 'switch'],
        ),
      // Nothing is made in a vault opened read-only.
      if (nameFromTemplate case final name? when !vaultReadOnly.value)
        for (final (path, title) in templates)
          PaletteCommand(
            'template:$path',
            'New from template: $title',
            () => name(path, title),
            keywords: const ['new', 'template', 'create', 'page'],
            hint: serverShown
                ? 'A new page from this template, in ${sidebar.section(sideOf(path))?.name ?? 'This device'}'
                : 'A new page from this template, its placeholders filled',
          ),
    ];
  }
}

// What each view command does, as React's palette says it.
const _viewHints = {
  PageMode.document: 'Show this page as a document again',
  PageMode.table: 'Show its sub-pages as a table',
  PageMode.kanban: 'Show its sub-pages as a board by status',
  PageMode.gallery: 'Show its sub-pages as cards',
  PageMode.list: 'Show its sub-pages as a list',
  PageMode.calendar: 'Show its sub-pages on a calendar, by their date',
};
