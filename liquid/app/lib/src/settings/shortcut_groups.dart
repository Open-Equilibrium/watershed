import '../shortcuts/keymap.dart';

class ShortcutEntry {
  const ShortcutEntry(Command this.command) : fixed = null, system = null;
  const ShortcutEntry.fixed(Fixed this.fixed) : command = null, system = null;

  const ShortcutEntry.system(String label, String keys)
    : system = (label, keys),
      command = null,
      fixed = null;

  final Command? command;
  final Fixed? fixed;
  final (String, String)? system;

  String get label => command?.label ?? fixed?.label ?? system!.$1;
  String get fixedKeys => fixed?.display ?? system!.$2;
  bool matches(ShortcutSettings settings, String query) {
    if (label.toLowerCase().contains(query)) return true;
    final action = command;
    return action == null
        ? fixedKeys.toLowerCase().contains(query)
        : settings
              .bindings(action)
              .any((key) => key.label.toLowerCase().contains(query));
  }
}

typedef ShortcutGroup = (
  String title,
  String? note,
  List<ShortcutEntry> entries,
);

const liquidKeyGroup = (
  'Liquid key',
  'every app',
  [
    ShortcutEntry.system('Open Liquid', 'tap ⇪'),
    ShortcutEntry.system('Caps Lock on or off', '⇧⇪'),
    ShortcutEntry.system('Show shortcuts in Liquid', 'hold ⇪'),
  ],
);

const List<ShortcutGroup> leftGroups = [
  (
    'App',
    'menu bar shows ⌘',
    [
      ShortcutEntry(.newSession),
      ShortcutEntry(.newBuiltInThread),
      ShortcutEntry(.newPage),
      ShortcutEntry(.newTab),
      ShortcutEntry(.closeTab),
      ShortcutEntry(.reopenTab),
      ShortcutEntry(.nextTab),
      ShortcutEntry(.previousTab),
      .fixed(.nextOrPreviousTab),
      ShortcutEntry(.goBack),
      ShortcutEntry(.goForward),
      ShortcutEntry(.nextArea),
      ShortcutEntry(.previousArea),
      ShortcutEntry(.previousThread),
      ShortcutEntry(.nextThread),
      ShortcutEntry(.nextRecentThread),
      ShortcutEntry(.previousRecentThread),
      ShortcutEntry(.previousTurn),
      ShortcutEntry(.nextTurn),
      ShortcutEntry(.toggleRead),
      ShortcutEntry(.openInEditor),
      ShortcutEntry(.settings),
      ShortcutEntry(.commandCenter),
      ShortcutEntry(.diff),
      ShortcutEntry(.terminal),
      ShortcutEntry(.usage),
      ShortcutEntry(.sessionDetails),
      ShortcutEntry(.toggleSidebar),
      ShortcutEntry(.rightPanel),
      ShortcutEntry(.maximizePanel),
      ShortcutEntry(.addPanelSurface),
      ShortcutEntry(.focusInput),
      ShortcutEntry(.findInThread),
      .fixed(.switchWorkspace),
      .fixed(.jumpToThread),
      .system('Select threads in the sidebar', '⇧-click'),
      .system('Add or remove a selected thread', '⌘-click'),
    ],
  ),
  (
    'Input area',
    null,
    [
      ShortcutEntry(.send),
      ShortcutEntry(.queue),
      ShortcutEntry(.sendInNewThread),
      ShortcutEntry(.steerQueued),
      ShortcutEntry(.stash),
      ShortcutEntry(.editQueued),
      .fixed(.newLine),
      ShortcutEntry(.chooseModel),
      ShortcutEntry(.chooseEffort),
      ShortcutEntry(.choosePermissions),
      ShortcutEntry(.chooseWorkspace),
      ShortcutEntry(.chooseBranch),
      ShortcutEntry(.chooseHost),
      ShortcutEntry(.stop),
      ShortcutEntry(.dismissNotice),
    ],
  ),
  (
    'Page',
    null,
    [
      ShortcutEntry(.toggleToDo),
      .fixed(.newBlockOrLine),
      .fixed(.addLink),
      .fixed(.findInDocument),
      .fixed(.clearFormatting),
      ShortcutEntry(.moveBlockUp),
      ShortcutEntry(.moveBlockDown),
      .fixed(.deleteBlock),
    ],
  ),
  (
    'Table',
    null,
    [
      ShortcutEntry(.openRow),
      ShortcutEntry(.openRowInNewTab),
      ShortcutEntry(.insertRowBelow),
      ShortcutEntry(.deleteRow),
      .fixed(.extendSelection),
      .fixed(.extendToEnd),
      .fixed(.selectRows),
      .fixed(.selectColumn),
      ShortcutEntry(.fillDown),
      .fixed(.clearCells),
    ],
  ),
];

const List<ShortcutGroup> rightGroups = [
  (
    'Terminal',
    null,
    [
      ShortcutEntry(.splitTerminal),
      ShortcutEntry(.splitTerminalVertically),
      ShortcutEntry(.newTerminal),
      .fixed(.findInTerminal),
    ],
  ),
  ('Files', null, [.fixed(.findInFile)]),
  (
    'Agent questions',
    null,
    [
      ShortcutEntry(.answer),
      ShortcutEntry(.answerEditor),
      .fixed(.moveThroughOptions),
      ShortcutEntry(.dismissQuestion),
    ],
  ),
  (
    'Diff',
    null,
    [
      .fixed(.previousOrNextFile),
      .fixed(.foldFolder),
      .fixed(.previousOrNextHunk),
      .fixed(.unifiedOrSplit),
      .fixed(.hideWhitespace),
      .fixed(.turnMenu),
    ],
  ),
  (
    'Browser',
    null,
    [
      .fixed(.browserFind),
      .fixed(.browserReload),
      .fixed(.browserZoomIn),
      .fixed(.browserZoomOut),
      .fixed(.browserResetZoom),
    ],
  ),
];

List<ShortcutGroup> matchingGroups(
  List<ShortcutGroup> groups,
  ShortcutSettings settings,
  String search,
) {
  final query = search.trim().toLowerCase();
  if (query.isEmpty) return groups;
  return [
    for (final (title, note, entries) in groups)
      if (entries.where((entry) => entry.matches(settings, query)).toList()
          case final shown when shown.isNotEmpty)
        (title, note, shown),
  ];
}
