import '../editing/spell_checker.dart';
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
  String get fixedKeys => fixed?.display ?? shownKeys(system!.$2);
  bool matches(ShortcutSettings settings, String query) {
    if (fixed?.spelling == true && !checker.enabled) return false;
    if (label.toLowerCase().contains(query)) return true;
    final action = command;
    return action == null
        ? fixedKeys.toLowerCase().contains(query)
        : settings
              .bindings(action)
              .any((key) => key.label.toLowerCase().contains(query));
  }
}

typedef ShortcutGroup = (String title, List<ShortcutEntry> entries);

const List<ShortcutGroup> leftGroups = [
  (
    'App',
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
      ShortcutEntry(.pinThread),
      ShortcutEntry(.settleThread),
      ShortcutEntry(.copyReference),
      ShortcutEntry(.openInEditor),
      ShortcutEntry(.settings),
      ShortcutEntry(.commandCenter),
      ShortcutEntry(.diff),
      ShortcutEntry(.terminal),
      ShortcutEntry(.browser),
      ShortcutEntry(.usage),
      ShortcutEntry(.sessionDetails),
      ShortcutEntry(.toggleSidebar),
      ShortcutEntry(.rightPanel),
      ShortcutEntry(.maximizePanel),
      ShortcutEntry(.addPanelSurface),
      ShortcutEntry(.focusInput),
      ShortcutEntry(.findInThread),
      ShortcutEntry(.filePicker),
      ShortcutEntry(.projectSearch),
      .fixed(.switchWorkspace),
      .fixed(.jumpToThread),
      .system('Select threads in the sidebar', '⇧-click'),
      .system('Add or remove a selected thread', '⌘-click'),
    ],
  ),
  (
    'Input area',
    [
      ShortcutEntry(.send),
      ShortcutEntry(.queue),
      ShortcutEntry(.sendInNewThread),
      ShortcutEntry(.steerQueued),
      ShortcutEntry(.stash),
      ShortcutEntry(.editQueued),
      .fixed(.newLine),
      .fixed(.nextMisspelling),
      .fixed(.spellingMenu),
      ShortcutEntry(.chooseModel),
      ShortcutEntry(.chooseEffort),
      ShortcutEntry(.chooseWorkspace),
      ShortcutEntry(.chooseBranch),
      ShortcutEntry(.chooseHost),
      ShortcutEntry(.stop),
      ShortcutEntry(.dismissNotice),
    ],
  ),
  (
    'Page',
    [
      ShortcutEntry(.toggleToDo),
      ShortcutEntry(.outline),
      .fixed(.newBlockOrLine),
      .fixed(.addLink),
      .fixed(.findInDocument),
      ShortcutEntry(.clearFormatting),
      ShortcutEntry(.moveBlockUp),
      ShortcutEntry(.moveBlockDown),
      .fixed(.deleteBlock),
    ],
  ),
  (
    'Table',
    [
      ShortcutEntry(.openRow),
      ShortcutEntry(.openRowInNewTab),
      ShortcutEntry(.insertRowBelow),
      ShortcutEntry(.deleteRow),
      .fixed(.extendSelection),
      .fixed(.extendToEnd),
      .fixed(.selectRows),
      ShortcutEntry(.selectColumn),
      ShortcutEntry(.fillDown),
      .fixed(.clearCells),
    ],
  ),
];

const List<ShortcutGroup> rightGroups = [
  (
    'Terminal',
    [
      ShortcutEntry(.splitTerminal),
      ShortcutEntry(.splitTerminalVertically),
      ShortcutEntry(.newTerminal),
      .fixed(.findInTerminal),
    ],
  ),
  ('Files', [.fixed(.findInFile)]),
  (
    'Agent questions',
    [
      ShortcutEntry(.answer),
      ShortcutEntry(.answerEditor),
      .fixed(.moveThroughOptions),
      ShortcutEntry(.dismissQuestion),
    ],
  ),
  (
    'Diff',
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
    [
      .fixed(.browserReload),
      .fixed(.browserZoomIn),
      .fixed(.browserZoomOut),
      .fixed(.browserResetZoom),
    ],
  ),
];

List<ShortcutGroup> get systemGroups => [
  (
    'System',
    [
      const ShortcutEntry.system('Undo', '⌘Z'),
      ShortcutEntry.system('Redo', controlLeads ? '⇧⌘Z / ⌘Y' : '⇧⌘Z'),
      if (controlLeads) ...const [
        ShortcutEntry.system('Full screen', 'F11'),
        ShortcutEntry.system('Quit', '⌘Q'),
      ],
    ],
  ),
];

List<ShortcutGroup> matchingGroups(
  List<ShortcutGroup> groups,
  ShortcutSettings settings,
  String search,
) {
  final query = search.trim().toLowerCase();
  if (query.isEmpty && checker.enabled) return groups;
  return [
    for (final (title, entries) in groups)
      if (entries.where((entry) => entry.matches(settings, query)).toList()
          case final shown when shown.isNotEmpty)
        (title, shown),
  ];
}
