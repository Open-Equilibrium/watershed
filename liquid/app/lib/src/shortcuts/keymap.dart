import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../editing/line_field.dart' show textFieldFocused;

bool get controlLeads =>
    defaultTargetPlatform == .linux || defaultTargetPlatform == .windows;

extension LeadingKey on HardwareKeyboard {
  bool get isLeadPressed => controlLeads ? isControlPressed : isMetaPressed;
  bool get isOtherLeadPressed =>
      controlLeads ? isMetaPressed : isControlPressed;
}

SingleActivator withLead(LogicalKeyboardKey key, {bool shift = false}) =>
    SingleActivator(
      key,
      meta: !controlLeads,
      control: controlLeads,
      shift: shift,
    );

String shownKeys(String keys) => !controlLeads
    ? keys
    : keys
          .replaceAllMapped(RegExp('([⌃⌥⇧⌘]+) ?(?=(-click)?)'), (match) {
            final held = match[1]!;
            final names = [
              if (held.contains(RegExp('[⌃⌘]'))) 'Ctrl',
              if (held.contains('⌥') || held.contains(RegExp('⌃.*⌘'))) 'Alt',
              if (held.contains('⇧')) 'Shift',
            ].join('+');
            return match[2] == null ? '$names+' : names;
          })
          .replaceAll('⏎', 'Enter')
          .replaceAll('⌫', 'Backspace')
          .replaceAll('⇥', 'Tab');

final ShortcutActivator escapeKey = const Keys(.escape).activator;

@immutable
class const Keys(
  final LogicalKeyboardKey key, {
  final bool meta = false,
  final bool alt = false,
  final bool shift = false,
  final bool control = false,
}) {
  ShortcutActivator get activator => _KeysActivator(this);

  ShortcutActivator get repeating => _KeysActivator(this, repeats: true);

  SingleActivator get menuShortcut => SingleActivator(
    key,
    meta: meta,
    alt: alt,
    shift: shift,
    control: control,
  );

  bool get lead => controlLeads ? control || meta : meta;

  Keys _on(Area area) => !controlLeads || !meta
      ? this
      : Keys(
          key,
          control: true,
          alt: alt || control || shift && area == .terminal,
          shift: shift || area == .terminal,
        );

  bool get types =>
      _editing.contains(key) ||
      (!lead && (key.keyLabel.runes.length == 1 || _numpad.contains(key)));

  static final _numpad = {
    LogicalKeyboardKey.numpad0,
    LogicalKeyboardKey.numpad1,
    LogicalKeyboardKey.numpad2,
    LogicalKeyboardKey.numpad3,
    LogicalKeyboardKey.numpad4,
    LogicalKeyboardKey.numpad5,
    LogicalKeyboardKey.numpad6,
    LogicalKeyboardKey.numpad7,
    LogicalKeyboardKey.numpad8,
    LogicalKeyboardKey.numpad9,
    LogicalKeyboardKey.numpadDecimal,
    LogicalKeyboardKey.numpadAdd,
    LogicalKeyboardKey.numpadSubtract,
    LogicalKeyboardKey.numpadMultiply,
    LogicalKeyboardKey.numpadDivide,
    LogicalKeyboardKey.numpadEqual,
    LogicalKeyboardKey.numpadComma,
    LogicalKeyboardKey.numpadParenLeft,
    LogicalKeyboardKey.numpadParenRight,
  };

  static final _editing = {
    LogicalKeyboardKey.arrowLeft,
    LogicalKeyboardKey.arrowRight,
    LogicalKeyboardKey.arrowUp,
    LogicalKeyboardKey.arrowDown,
    LogicalKeyboardKey.backspace,
    LogicalKeyboardKey.delete,
    LogicalKeyboardKey.tab,
    LogicalKeyboardKey.home,
    LogicalKeyboardKey.end,
    LogicalKeyboardKey.pageUp,
    LogicalKeyboardKey.pageDown,
  };

  String get label {
    final name = _names[key] ?? key.keyLabel.toUpperCase();
    return controlLeads
        ? [
            if (control) 'Ctrl',
            if (alt) 'Alt',
            if (shift) 'Shift',
            if (meta) 'Super',
            shownKeys(name),
          ].join('+')
        : [
            if (control) '⌃',
            if (alt) '⌥',
            if (shift) '⇧',
            if (meta) '⌘',
            name,
          ].join();
  }

  static final _names = {
    LogicalKeyboardKey.enter: '⏎',
    LogicalKeyboardKey.escape: 'esc',
    LogicalKeyboardKey.space: 'Space',
    LogicalKeyboardKey.tab: '⇥',
    LogicalKeyboardKey.backspace: '⌫',
    LogicalKeyboardKey.arrowLeft: '←',
    LogicalKeyboardKey.arrowRight: '→',
    LogicalKeyboardKey.arrowUp: '↑',
    LogicalKeyboardKey.arrowDown: '↓',
    LogicalKeyboardKey.pageUp: 'Page Up',
    LogicalKeyboardKey.pageDown: 'Page Down',
  };

  factory Keys.pressed(LogicalKeyboardKey key, HardwareKeyboard keyboard) =>
      Keys(
        key,
        meta: keyboard.isMetaPressed,
        alt: keyboard.isAltPressed,
        shift: keyboard.isShiftPressed,
        control: keyboard.isControlPressed,
      );

  String encode() => [
    if (meta) 'meta',
    if (alt) 'alt',
    if (shift) 'shift',
    if (control) 'control',
    '0x${key.keyId.toRadixString(16)}',
  ].join('+');

  static Keys? decode(Object? text) {
    if (text is! String) return null;
    final parts = text.split('+');
    final id = parts.removeLast();
    final value = id.startsWith('0x')
        ? int.tryParse(id.substring(2), radix: 16)
        : null;
    if (value == null ||
        parts.any((part) => !_modifiers.contains(part)) ||
        parts.toSet().length != parts.length) {
      return null;
    }
    return Keys(
      LogicalKeyboardKey.findKeyByKeyId(value) ?? LogicalKeyboardKey(value),
      meta: parts.contains('meta'),
      alt: parts.contains('alt'),
      shift: parts.contains('shift'),
      control: parts.contains('control'),
    );
  }

  static const _modifiers = {'meta', 'alt', 'shift', 'control'};

  @override
  bool operator ==(Object other) =>
      other is Keys &&
      other.key == key &&
      other.meta == meta &&
      other.alt == alt &&
      other.shift == shift &&
      other.control == control;

  @override
  int get hashCode => Object.hash(key, meta, alt, shift, control);

  @override
  String toString() => label;
}

class const _KeysActivator(
  final Keys keys, {
  final bool repeats = false,
  final bool whileTyping = true,
}) extends ShortcutActivator {
  @override
  Iterable<LogicalKeyboardKey> get triggers => [keys.key];

  @override
  bool accepts(KeyEvent event, HardwareKeyboard state) =>
      (event is KeyDownEvent || (repeats && event is KeyRepeatEvent)) &&
      event.logicalKey == keys.key &&
      state.isMetaPressed == keys.meta &&
      state.isAltPressed == keys.alt &&
      state.isShiftPressed == keys.shift &&
      state.isControlPressed == keys.control &&
      !_typesWithAltGr(event, state) &&
      (whileTyping || !_typing) &&
      !(controlLeads &&
          keys.alt &&
          (keys.key == .arrowLeft || keys.key == .arrowRight) &&
          textFieldFocused);

  static bool _typesWithAltGr(KeyEvent event, HardwareKeyboard state) =>
      defaultTargetPlatform == .windows &&
      state.isControlPressed &&
      state.logicalKeysPressed.contains(LogicalKeyboardKey.altRight) &&
      (event.character?.codeUnitAt(0) ?? 0) >= 0x20;

  static bool get _typing =>
      primaryFocus?.context
          ?.findAncestorWidgetOfExactType<EditableText>()
          ?.readOnly ==
      false;

  @override
  String debugDescribeKeys() => keys.label;
}

enum Area() {
  app,
  input,
  question,
  diff,
  page,
  table,
  browser,
  terminal,
  files,
}

enum Fixed(
  final String label,
  final Area area,
  final String _display,
  final List<Keys> _keys, {
  final bool repeats = true,
}) {
  nextMisspelling('Next misspelling', .input, '⌘;', [
    Keys(.semicolon, meta: true),
    Keys(.semicolon, meta: true, shift: true),
  ], repeats: false),
  spellingMenu('Open context menu', .input, '⌃⏎', [
    Keys(.enter, control: true),
  ], repeats: false),
  newLine('New line', .input, '⇧⏎', [Keys(.enter, shift: true)]),
  newBlockOrLine('New block or line', .page, '⏎ ⇧⏎', [
    Keys(.enter),
    Keys(.enter, shift: true),
  ]),
  moveThroughOptions('Move through options', .question, '↑↓', [
    Keys(.arrowUp),
    Keys(.arrowDown),
  ]),
  previousOrNextFile('Previous or next file', .diff, '↑↓', [
    Keys(.arrowUp),
    Keys(.arrowDown),
  ]),
  foldFolder('Fold or unfold the folder', .diff, '←→', [
    Keys(.arrowLeft),
    Keys(.arrowRight),
  ]),
  previousOrNextHunk('Previous or next change', .diff, '⌥↑↓', [
    Keys(.arrowUp, alt: true),
    Keys(.arrowDown, alt: true),
  ]),
  unifiedOrSplit('Unified or split', .diff, 'U', [Keys(.keyU)], repeats: false),
  hideWhitespace('Hide or show whitespace changes', .diff, 'W', [
    Keys(.keyW),
  ], repeats: false),
  turnMenu('Choose the turn', .diff, 'T', [Keys(.keyT)], repeats: false),
  addLink('Add or edit a link on selected text', .page, '⌘K', [
    Keys(.keyK, meta: true),
  ], repeats: false),
  findInDocument('Find in the document', .page, '⌘F', [
    Keys(.keyF, meta: true),
  ], repeats: false),
  deleteBlock('Delete the selected Block', .page, '⌫', [
    Keys(.backspace),
    Keys(.delete),
  ], repeats: false),
  extendSelection('Extend the selection', .table, '⇧↑↓←→', [
    Keys(.arrowUp, shift: true),
    Keys(.arrowDown, shift: true),
    Keys(.arrowLeft, shift: true),
    Keys(.arrowRight, shift: true),
  ]),
  extendToEnd('Extend to the end of the values', .table, '⇧⌘↑↓←→', [
    Keys(.arrowUp, shift: true, meta: true),
    Keys(.arrowDown, shift: true, meta: true),
    Keys(.arrowLeft, shift: true, meta: true),
    Keys(.arrowRight, shift: true, meta: true),
  ], repeats: false),
  selectRows('Select rows', .table, '⇧Space', [
    Keys(.space, shift: true),
  ], repeats: false),
  clearCells('Clear the cells', .table, '⌫', [
    Keys(.backspace),
    Keys(.delete),
  ], repeats: false),
  browserZoomIn('Zoom in', .browser, '⌘=', [
    Keys(.equal, meta: true),
    Keys(.equal, meta: true, shift: true),
  ], repeats: false),
  browserZoomOut('Zoom out', .browser, '⌘-', [
    Keys(.minus, meta: true),
  ], repeats: false),
  browserResetZoom('Reset zoom', .browser, '⌘0', [
    Keys(.digit0, meta: true),
  ], repeats: false),
  browserReload('Refresh', .browser, '⌘R', [
    Keys(.keyR, meta: true),
  ], repeats: false),
  findInFile('Find in file', .files, '⌘F', [
    Keys(.keyF, meta: true),
  ], repeats: false),
  findInTerminal('Find in terminal', .terminal, '⌘F', [
    Keys(.keyF, meta: true),
  ], repeats: false),
  nextOrPreviousTab('Next or previous tab', .app, '⌃⇥ / ⌃⇧⇥', [
    Keys(.tab, control: true),
    Keys(.tab, control: true, shift: true),
  ]),
  switchWorkspace('Switch to a Workspace', .app, '⌥⌘1–⌥⌘9', [
    Keys(.digit1, meta: true, alt: true),
    Keys(.digit2, meta: true, alt: true),
    Keys(.digit3, meta: true, alt: true),
    Keys(.digit4, meta: true, alt: true),
    Keys(.digit5, meta: true, alt: true),
    Keys(.digit6, meta: true, alt: true),
    Keys(.digit7, meta: true, alt: true),
    Keys(.digit8, meta: true, alt: true),
    Keys(.digit9, meta: true, alt: true),
  ], repeats: false),
  jumpToThread('Jump to a thread', .app, '⌘1–⌘9', [
    Keys(.digit1, meta: true),
    Keys(.digit2, meta: true),
    Keys(.digit3, meta: true),
    Keys(.digit4, meta: true),
    Keys(.digit5, meta: true),
    Keys(.digit6, meta: true),
    Keys(.digit7, meta: true),
    Keys(.digit8, meta: true),
    Keys(.digit9, meta: true),
  ], repeats: false);

  List<Keys> get keys => controlLeads && this == spellingMenu
      ? const [Keys(.f10, shift: true)]
      : [for (final keys in _keys) keys._on(area)];

  String get display => controlLeads && _keys.length == 1
      ? keys.single.label
      : shownKeys(_display);

  bool get spelling => this == nextMisspelling || this == spellingMenu;

  Map<ShortcutActivator, VoidCallback> bind(List<VoidCallback> actions) {
    assert(actions.length == keys.length, '$name binds ${keys.length} keys');
    return {
      for (final (index, keys) in this.keys.indexed)
        _KeysActivator(keys, repeats: repeats, whileTyping: area != .diff):
            actions[index],
    };
  }
}

enum Command {
  newSession('New thread', .app, Keys(.keyN, meta: true)),
  newBuiltInThread(
    'New thread with Tide',
    .app,
    Keys(.keyN, meta: true, alt: true),
  ),
  newPage('New Page', .app, Keys(.keyN, meta: true, shift: true)),
  newTab('New tab', .app, Keys(.keyT, meta: true)),
  closeTab('Close tab', .app, Keys(.keyW, meta: true)),
  reopenTab('Reopen closed tab', .app, Keys(.keyT, meta: true, shift: true)),
  nextTab('Next tab', .app, Keys(.arrowRight, meta: true, alt: true)),
  previousTab('Previous tab', .app, Keys(.arrowLeft, meta: true, alt: true)),
  previousThread(
    'Previous thread',
    .app,
    Keys(.bracketLeft, meta: true, shift: true),
  ),
  nextThread('Next thread', .app, Keys(.bracketRight, meta: true, shift: true)),
  goBack('Go back', .app, Keys(.bracketLeft, meta: true)),
  goForward('Go forward', .app, Keys(.bracketRight, meta: true)),
  nextRecentThread.unbound('Next recent thread', .app),
  previousRecentThread.unbound('Previous recent thread', .app),
  previousTurn.unbound('Previous turn', .app),
  nextTurn.unbound('Next turn', .app),
  toggleRead.unbound('Mark the thread read or unread', .app),
  nextArea('Focus the next area', .app, Keys(.f6)),
  previousArea('Focus the previous area', .app, Keys(.f6, shift: true)),
  openInEditor('Open in your editor', .app, Keys(.keyO, meta: true)),
  settings('Settings…', .app, Keys(.comma, meta: true)),
  commandCenter('Command Center', .app, Keys(.keyK, meta: true)),
  diff('Diff', .app, Keys(.keyD, meta: true)),
  terminal('Terminal', .app, Keys(.keyJ, meta: true)),
  browser('Browser', .app, Keys(.keyJ, meta: true, shift: true)),
  usage('Usage', .app, Keys(.keyU, meta: true)),
  sessionDetails('Thread details', .app, Keys(.keyB, meta: true, shift: true)),
  pinThread(
    'Pin or unpin the thread',
    .app,
    Keys(.keyP, meta: true, shift: true),
  ),
  settleThread(
    'Settle or un-settle the thread',
    .app,
    Keys(.keyS, meta: true, shift: true),
  ),
  copyReference(
    'Copy thread reference',
    .app,
    Keys(.keyC, meta: true, shift: true),
  ),
  toggleSidebar(
    'Show or hide the sidebar',
    .app,
    Keys(.keyS, meta: true, control: true),
  ),
  rightPanel('Right panel', .app, Keys(.keyB, meta: true, alt: true)),
  splitTerminal(
    'Split terminal horizontally',
    .terminal,
    Keys(.keyD, meta: true),
  ),
  splitTerminalVertically(
    'Split terminal vertically',
    .terminal,
    Keys(.keyD, meta: true, shift: true),
  ),
  newTerminal('New terminal', .terminal, Keys(.keyN, meta: true)),
  addPanelSurface.unbound('Add panel surface', .app),
  maximizePanel(
    'Maximize or restore the right panel',
    .app,
    Keys(.keyE, meta: true, alt: true),
  ),
  focusInput('Focus input', .app, Keys(.keyL, meta: true)),
  findInThread('Find in the thread', .app, Keys(.keyF, meta: true)),
  filePicker('File picker', .app, Keys(.keyP, meta: true)),
  projectSearch('Project search', .app, Keys(.keyF, meta: true, shift: true)),
  chooseModel('Choose the model', .app, Keys(.keyM, meta: true, shift: true)),
  chooseEffort('Choose the effort', .app, Keys(.keyE, meta: true, shift: true)),
  chooseWorkspace(
    'Choose the checkout or a new worktree',
    .app,
    Keys(.keyX, meta: true, shift: true),
  ),
  chooseBranch('Choose the branch', .app, Keys(.keyG, meta: true, shift: true)),
  chooseHost(
    'Choose the agent host',
    .app,
    Keys(.keyH, meta: true, shift: true),
  ),
  dismissNotice('Dismiss a notification', .app, Keys(.escape)),
  send('Send, or steer a running agent', .input, Keys(.enter)),
  queue('Queue, or send and move on', .input, Keys(.enter, meta: true)),
  sendInNewThread(
    'Send and start a new thread',
    .input,
    Keys(.enter, meta: true, alt: true),
  ),
  stash('Stash the prompt, or open the stash', .input, Keys(.keyS, meta: true)),
  steerQueued(
    'Send the queued message now',
    .input,
    Keys(.enter, meta: true, shift: true),
  ),
  editQueued('Edit the last queued message', .input, Keys(.arrowUp, alt: true)),
  outline('Show Outline', .page, Keys(.keyO, meta: true, shift: true)),
  toggleToDo('Tick or untick a to-do', .page, Keys(.enter, meta: true)),
  clearFormatting('Clear formatting', .page, Keys(.backslash, meta: true)),
  selectColumn('Select the column', .table, Keys(.space, control: true)),
  insertRowBelow('Insert a row below', .table, Keys(.enter, shift: true)),
  fillDown('Fill down', .table, Keys(.keyD, meta: true)),
  openRow('Open the selected row as a Page', .table, Keys(.space)),
  openRowInNewTab(
    'Open the row as a Page in a new tab, or from its card',
    .table,
    Keys(.enter, meta: true),
  ),
  deleteRow('Delete the selected row', .table, Keys(.backspace, meta: true)),
  moveBlockUp(
    'Move the selected Block up',
    .page,
    Keys(.arrowUp, meta: true, shift: true),
  ),
  moveBlockDown(
    'Move the selected Block down',
    .page,
    Keys(.arrowDown, meta: true, shift: true),
  ),
  stop('Stop the run', .input, Keys(.escape)),
  answer('Answer, or confirm', .question, Keys(.enter)),
  answerEditor(
    'Answer an editor question',
    .question,
    Keys(.enter, meta: true),
  ),
  dismissQuestion('Dismiss', .question, Keys(.escape));

  const Command(this.label, this.area, this._keys);

  const Command.unbound(this.label, this.area) : _keys = null;

  final String label;
  final Area area;

  final Keys? _keys;

  Keys? get keys => switch (this) {
    .nextTab when controlLeads => const Keys(.pageDown, control: true),
    .previousTab when controlLeads => const Keys(.pageUp, control: true),
    _ => _keys?._on(area),
  };
}

enum Profile(final String label) {
  standard('Standard'),
  custom('Custom'),
}

const _menuCommands = {
  Command.settings,
  Command.newSession,
  Command.newPage,
  Command.newTab,
  Command.closeTab,
  Command.reopenTab,
  Command.nextTab,
  Command.previousTab,
  Command.diff,
  Command.terminal,
  Command.usage,
  Command.sessionDetails,
  Command.toggleSidebar,
  Command.focusInput,
};

String? reserved(Command command, Keys keys, {bool spelling = true}) {
  if (spelling && {Area.page, Area.input, Area.app}.contains(command.area)) {
    for (final fixed in Fixed.values) {
      if (fixed.spelling && fixed.keys.contains(keys)) return fixed.label;
    }
  }
  final inMenu = keys.meta && _menuCommands.contains(command);
  for (final (area, reserved, use) in _reserved) {
    if (area == null
        ? reserved == keys
        : (inMenu || area == command.area) && reserved == keys) {
      return use;
    }
  }
  final typing = {
    Area.app,
    Area.input,
    Area.question,
    Area.page,
  }.contains(command.area);
  return typing && keys.types ? 'typing' : null;
}

List<(Area?, Keys, String)> get _reserved => <(Area?, Keys, String)>[
  for (final keys in Fixed.switchWorkspace.keys)
    (null, keys, 'switching Workspaces'),
  if (!controlLeads) ...const [
    (null, Keys(.keyQ, meta: true), 'Quit'),
    (null, Keys(.keyH, meta: true), 'Hide'),
    (null, Keys(.keyH, meta: true, alt: true), 'Hide Others'),
    (null, Keys(.keyM, meta: true), 'Minimize'),
    (null, Keys(.keyF, meta: true, control: true), 'Full Screen'),
  ],
  if (controlLeads) ...const [
    (null, Keys(.keyQ, control: true), 'Quit'),
    (null, Keys(.f11), 'Full Screen'),
    (null, Keys(.keyY, control: true), 'Redo'),
  ],
  for (final (keys, use) in const [
    (Keys(.keyC, meta: true), 'Copy'),
    (Keys(.keyV, meta: true), 'Paste'),
    (Keys(.keyV, meta: true, shift: true), 'Paste as Plain Text'),
    (Keys(.keyX, meta: true), 'Cut'),
    (Keys(.keyA, meta: true), 'Select All'),
    (Keys(.keyZ, meta: true), 'Undo'),
    (Keys(.keyZ, meta: true, shift: true), 'Redo'),
  ])
    (null, keys._on(.app), use),
  for (final fixed in Fixed.values)
    if (!fixed.spelling)
      for (final keys in fixed.keys) (fixed.area, keys, fixed.label),
];

@immutable
class const ShortcutSettings._(
  final Profile profile,
  final Map<Command, List<Keys>>? custom,
) {
  factory ShortcutSettings.standard() => const ._(.standard, null);

  Map<Command, List<Keys>> get changes =>
      profile == .custom ? custom! : const {};

  static List<Keys> _defaults(Command command) => [
    ?command.keys,
    if (controlLeads && command == .goBack) const Keys(.arrowLeft, alt: true),
    if (controlLeads && command == .goForward)
      const Keys(.arrowRight, alt: true),
  ];

  List<Keys> bindings(Command command) =>
      changes[command] ?? _defaults(command);

  bool pressed(KeyEvent event, Command command) =>
      bindings(command).any((keys) => keys.activator.accepts(event, .instance));

  Map<ShortcutActivator, VoidCallback> bind(
    Map<Command, VoidCallback> actions,
  ) => {
    for (final MapEntry(key: command, value: action) in actions.entries)
      for (final keys in bindings(command)) keys.activator: action,
  };

  String label(Command command) => bindings(command).firstOrNull?.label ?? '';

  Keys? menu(Command command) =>
      bindings(command).where((keys) => keys.meta).firstOrNull;

  bool changed(Command command) => changes.containsKey(command);

  String defaultLabel(Command command) =>
      _defaults(command).firstOrNull?.label ?? '';

  static bool _runsSame(
    Command command,
    Keys keys,
    Command other,
    Keys bound,
  ) =>
      bound == keys &&
      (command.area == other.area ||
          (command.area == .app || other.area == .app) &&
              command.area != .terminal &&
              other.area != .terminal &&
              bound.lead);

  List<Command> conflicts(Command command, Keys keys) => [
    for (final other in Command.values)
      if (other != command &&
          bindings(other)
              .any((bound) => _runsSame(command, keys, other, bound)))
        other,
  ];

  Map<Command, List<Keys>>? get replaced =>
      profile != .custom && (custom?.isNotEmpty ?? false) ? custom : null;

  ShortcutSettings change(
    Command command,
    Keys? keys, {
    Iterable<Command> clear = const [],
  }) {
    final next = {...changes};
    void put(Command command, List<Keys> list) {
      if (listEquals(list, _defaults(command))) {
        next.remove(command);
      } else {
        next[command] = list;
      }
    }

    put(command, [
      ?keys,
      ...bindings(command).skip(1).where((other) => other != keys),
    ]);
    if (keys != null) {
      for (final owner in clear) {
        put(owner, [
          ...bindings(owner)
              .where((bound) => !_runsSame(command, keys, owner, bound)),
        ]);
      }
    }
    return ._(.custom, next);
  }

  ShortcutSettings reset(Command command) =>
      profile == .custom ? ._(.custom, {...changes}..remove(command)) : this;

  ShortcutSettings resetTaking(Command command) {
    if (profile != .custom) return this;
    final defaults = _defaults(command);
    final next = {...changes}..remove(command);
    for (final other in Command.values) {
      if (other == command) continue;
      final bound = bindings(other);
      final kept = [
        for (final keys in bound)
          if (!defaults.any(
            (restored) => _runsSame(command, restored, other, keys),
          ))
            keys,
      ];
      if (kept.length == bound.length) continue;
      if (listEquals(kept, _defaults(other))) {
        next.remove(other);
      } else {
        next[other] = kept;
      }
    }
    return ._(.custom, next);
  }

  ShortcutSettings resetAll() => profile == .custom ? .standard() : this;

  ShortcutSettings choose(Profile profile) => switch (profile) {
    .custom => ._(.custom, custom ?? const {}),
    _ => ._(profile, custom),
  };

  Map<String, Object?> toJson() => {
    'version': 1,
    'profile': profile.name,
    if (custom case final custom?)
      'custom': {
        'changes': {
          for (final entry in custom.entries)
            entry.key.name: [for (final keys in entry.value) keys.encode()],
        },
      },
  };

  static ShortcutSettings? fromJson(Map<String, Object?> json) {
    final stored = json['profile'];
    final profile = stored == 'liquidKey'
        ? Profile.standard
        : Profile.values.asNameMap()[stored];
    if (json['version'] != 1 || profile == null) return null;
    final custom = _custom(json['custom']);
    if (profile == Profile.custom && custom == null) return null;
    return ._(profile, custom);
  }

  static Map<Command, List<Keys>>? _custom(Object? json) {
    if (json is! Map<String, Object?>) return null;
    final commands = Command.values.asNameMap();
    final changes = <Command, List<Keys>>{};
    if (json['changes'] case final Map<String, Object?> stored) {
      for (final MapEntry(:key, :value) in stored.entries) {
        final command = commands[key];
        if (command == null || value is! List) continue;
        final ordinary = [
          for (final keys in value)
            if (keys is! String || !keys.startsWith('liquid+')) keys,
        ];
        final keys = ordinary.map(Keys.decode).toList();
        if (keys.contains(null)) continue;
        final had = ordinary.length < value.length;
        if (had && (keys.isEmpty || listEquals(keys, _defaults(command)))) {
          continue;
        }
        changes[command] = keys.nonNulls.toSet().toList();
      }
    }
    return _leaveTakenDefaultsUnbound(changes);
  }

  static Map<Command, List<Keys>> _leaveTakenDefaultsUnbound(
    Map<Command, List<Keys>> changes,
  ) {
    final own = [
      for (final MapEntry(key: owner, value: bound) in changes.entries)
        for (final keys in bound) (owner, keys),
    ];
    bool taken(Command command, Keys keys) =>
        own.any((it) => _runsSame(command, keys, it.$1, it.$2));
    final result = {...changes};
    for (final command in Command.values) {
      if (changes.containsKey(command)) continue;
      final defaults = _defaults(command);
      if (defaults.any((keys) => taken(command, keys))) {
        result[command] = [
          for (final keys in defaults)
            if (!taken(command, keys)) keys,
        ];
      }
    }
    return result;
  }

  @override
  bool operator ==(Object other) =>
      other is ShortcutSettings &&
      other.profile == profile &&
      mapEquals(other._encoded, _encoded);

  Map<Command, String>? get _encoded => custom?.map(
    (command, keys) =>
        MapEntry(command, keys.map((keys) => keys.encode()).join(' ')),
  );

  @override
  int get hashCode => Object.hash(profile, custom?.length);
}

class const Keymap({super.key, required super.notifier, required super.child})
    extends InheritedNotifier<ValueListenable<ShortcutSettings>> {
  static ShortcutSettings of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<Keymap>()?.notifier?.value ??
      _standard;

  static final _standard = ShortcutSettings.standard();
}
