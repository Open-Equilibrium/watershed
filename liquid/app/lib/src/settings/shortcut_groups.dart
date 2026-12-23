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
      ShortcutEntry(Command.newSession),
      ShortcutEntry(Command.newBuiltInThread),
      ShortcutEntry(Command.newPage),
      ShortcutEntry(Command.newTab),
      ShortcutEntry(Command.closeTab),
      ShortcutEntry(Command.reopenTab),
      ShortcutEntry(Command.nextTab),
      ShortcutEntry(Command.previousTab),
      ShortcutEntry.fixed(Fixed.nextOrPreviousTab),
      ShortcutEntry(Command.goBack),
      ShortcutEntry(Command.goForward),
      ShortcutEntry(Command.nextArea),
      ShortcutEntry(Command.previousArea),
      ShortcutEntry(Command.previousThread),
      ShortcutEntry(Command.nextThread),
      ShortcutEntry(Command.nextRecentThread),
      ShortcutEntry(Command.previousRecentThread),
      ShortcutEntry(Command.previousTurn),
      ShortcutEntry(Command.nextTurn),
      ShortcutEntry(Command.toggleRead),
      ShortcutEntry(Command.openInEditor),
      ShortcutEntry(Command.settings),
      ShortcutEntry(Command.commandCenter),
      ShortcutEntry(Command.diff),
      ShortcutEntry(Command.terminal),
      ShortcutEntry(Command.usage),
      ShortcutEntry(Command.sessionDetails),
      ShortcutEntry(Command.toggleSidebar),
      ShortcutEntry(Command.rightPanel),
      ShortcutEntry(Command.maximizePanel),
      ShortcutEntry(Command.addPanelSurface),
      ShortcutEntry(Command.focusInput),
      ShortcutEntry(Command.findInThread),
      ShortcutEntry.fixed(Fixed.switchWorkspace),
      ShortcutEntry.fixed(Fixed.jumpToThread),
      ShortcutEntry.system('Select threads in the sidebar', '⇧-click'),
      ShortcutEntry.system('Add or remove a selected thread', '⌘-click'),
    ],
  ),
  (
    'Input area',
    null,
    [
      ShortcutEntry(Command.send),
      ShortcutEntry(Command.queue),
      ShortcutEntry(Command.sendInNewThread),
      ShortcutEntry(Command.steerQueued),
      ShortcutEntry(Command.stash),
      ShortcutEntry(Command.editQueued),
      ShortcutEntry.fixed(Fixed.newLine),
      ShortcutEntry(Command.chooseModel),
      ShortcutEntry(Command.chooseEffort),
      ShortcutEntry(Command.choosePermissions),
      ShortcutEntry(Command.chooseWorkspace),
      ShortcutEntry(Command.chooseBranch),
      ShortcutEntry(Command.chooseHost),
      ShortcutEntry(Command.stop),
      ShortcutEntry(Command.dismissNotice),
    ],
  ),
  (
    'Page',
    null,
    [
      ShortcutEntry(Command.toggleToDo),
      ShortcutEntry.fixed(Fixed.newBlockOrLine),
      ShortcutEntry.fixed(Fixed.addLink),
      ShortcutEntry.fixed(Fixed.findInDocument),
      ShortcutEntry.fixed(Fixed.clearFormatting),
      ShortcutEntry(Command.moveBlockUp),
      ShortcutEntry(Command.moveBlockDown),
      ShortcutEntry.fixed(Fixed.deleteBlock),
    ],
  ),
  (
    'Table',
    null,
    [
      ShortcutEntry(Command.openRow),
      ShortcutEntry(Command.openRowInNewTab),
      ShortcutEntry(Command.insertRowBelow),
      ShortcutEntry(Command.deleteRow),
    ],
  ),
];

const List<ShortcutGroup> rightGroups = [
  (
    'Terminal',
    null,
    [
      ShortcutEntry(Command.splitTerminal),
      ShortcutEntry(Command.splitTerminalVertically),
      ShortcutEntry(Command.newTerminal),
      ShortcutEntry.fixed(Fixed.findInTerminal),
    ],
  ),
  ('Files', null, [ShortcutEntry.fixed(Fixed.findInFile)]),
  (
    'Agent questions',
    null,
    [
      ShortcutEntry(Command.answer),
      ShortcutEntry(Command.answerEditor),
      ShortcutEntry.fixed(Fixed.moveThroughOptions),
      ShortcutEntry(Command.dismissQuestion),
    ],
  ),
  (
    'Diff',
    null,
    [
      ShortcutEntry.fixed(Fixed.previousOrNextFile),
      ShortcutEntry.fixed(Fixed.foldFolder),
      ShortcutEntry.fixed(Fixed.previousOrNextHunk),
      ShortcutEntry.fixed(Fixed.unifiedOrSplit),
      ShortcutEntry.fixed(Fixed.hideWhitespace),
      ShortcutEntry.fixed(Fixed.turnMenu),
    ],
  ),
  (
    'Browser',
    null,
    [
      ShortcutEntry.fixed(Fixed.browserFind),
      ShortcutEntry.fixed(Fixed.browserReload),
      ShortcutEntry.fixed(Fixed.browserZoomIn),
      ShortcutEntry.fixed(Fixed.browserZoomOut),
      ShortcutEntry.fixed(Fixed.browserResetZoom),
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
