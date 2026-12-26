import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

const liquidKey = LogicalKeyboardKey.f18;

final ShortcutActivator escapeKey = const Keys(.escape).activator;

@immutable
class const Keys(
  final LogicalKeyboardKey key, {
  final bool liquid = false,
  final bool meta = false,
  final bool alt = false,
  final bool shift = false,
  final bool control = false,
}) {
  ShortcutActivator get activator => _KeysActivator(this);

  ShortcutActivator get repeating => _KeysActivator(this, repeats: true);

  Keys get withoutLiquid =>
      Keys(key, meta: meta, alt: alt, shift: shift, control: control);

  SingleActivator? get menuShortcut => liquid
      ? null
      : SingleActivator(
          key,
          meta: meta,
          alt: alt,
          shift: shift,
          control: control,
        );

  bool get types =>
      !liquid &&
      (_editing.contains(key) ||
          (!meta && (key.keyLabel.runes.length == 1 || _numpad.contains(key))));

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

  String get label => [
    if (control) '⌃',
    if (alt) '⌥',
    if (shift) '⇧',
    if (liquid) '⇪',
    if (meta) '⌘',
    _names[key] ?? key.keyLabel.toUpperCase(),
  ].join();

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
  };

  factory Keys.pressed(LogicalKeyboardKey key, HardwareKeyboard keyboard) =>
      Keys(
        key,
        liquid: keyboard.logicalKeysPressed.contains(liquidKey),
        meta: keyboard.isMetaPressed,
        alt: keyboard.isAltPressed,
        shift: keyboard.isShiftPressed,
        control: keyboard.isControlPressed,
      );

  String encode() => [
    if (liquid) 'liquid',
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
      liquid: parts.contains('liquid'),
      meta: parts.contains('meta'),
      alt: parts.contains('alt'),
      shift: parts.contains('shift'),
      control: parts.contains('control'),
    );
  }

  static const _modifiers = {'liquid', 'meta', 'alt', 'shift', 'control'};

  @override
  bool operator ==(Object other) =>
      other is Keys &&
      other.key == key &&
      other.liquid == liquid &&
      other.meta == meta &&
      other.alt == alt &&
      other.shift == shift &&
      other.control == control;

  @override
  int get hashCode => Object.hash(key, liquid, meta, alt, shift, control);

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
      state.logicalKeysPressed.contains(liquidKey) == keys.liquid &&
      state.isMetaPressed == keys.meta &&
      state.isAltPressed == keys.alt &&
      state.isShiftPressed == keys.shift &&
      state.isControlPressed == keys.control &&
      (whileTyping || !_typing);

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
  final String display,
  final List<Keys> keys, {
  final bool repeats = true,
}) {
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
  addLink('Add or edit a link', .page, '⌘K', [
    Keys(.keyK, meta: true),
  ], repeats: false),
  findInDocument('Find in the document', .page, '⌘F', [
    Keys(.keyF, meta: true),
  ], repeats: false),
  clearFormatting('Clear formatting', .page, '⌘\\', [
    Keys(.backslash, meta: true),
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
  selectRows('Select whole rows', .table, '⇧Space', [
    Keys(.space, shift: true),
  ], repeats: false),
  selectColumn('Select the column', .table, '⌃Space', [
    Keys(.space, control: true),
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
  browserFind('Find on page', .browser, '⌘F', [
    Keys(.keyF, meta: true),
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
  nextOrPreviousTab('Next or previous tab', .app, '⌃⇥ ⌃⇧⇥', [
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
  newSession('New thread', .app, Keys(.keyN, meta: true), liquid: true),
  newBuiltInThread(
    'New thread with Tide',
    .app,
    Keys(.keyN, meta: true, alt: true),
    liquid: true,
  ),
  newPage('New Page', .app, Keys(.keyN, meta: true, shift: true)),
  newTab('New tab', .app, Keys(.keyT, meta: true), liquid: true),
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
  commandCenter('Command Center', .app, Keys(.keyK, meta: true), liquid: true),
  diff('Diff', .app, Keys(.keyD, meta: true), liquid: true),
  terminal('Terminal', .app, Keys(.keyJ, meta: true), liquid: true),
  browser('Browser', .app, Keys(.keyJ, meta: true, shift: true)),
  usage('Usage', .app, Keys(.keyU, meta: true), liquid: true),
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
    liquid: true,
  ),
  rightPanel(
    'Right panel',
    .app,
    Keys(.keyB, meta: true, alt: true),
    liquid: true,
  ),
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
  focusInput('Focus input', .app, Keys(.keyL, meta: true), liquid: true),
  findInThread(
    'Find in the thread',
    .app,
    Keys(.keyF, meta: true),
    liquid: true,
  ),
  filePicker('File picker', .app, Keys(.keyP, meta: true), liquid: true),
  projectSearch('Project search', .app, Keys(.keyF, meta: true, shift: true)),
  chooseModel('Choose the model', .app, Keys(.keyM, meta: true, shift: true)),
  chooseEffort('Choose the effort', .app, Keys(.keyE, meta: true, shift: true)),
  choosePermissions(
    'Choose the permissions',
    .app,
    Keys(.keyA, meta: true, shift: true),
  ),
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
  toggleToDo(
    'Tick or untick a to-do',
    .page,
    Keys(.enter, meta: true),
    liquid: true,
  ),
  insertRowBelow('Insert a row below', .table, Keys(.enter, shift: true)),
  fillDown('Fill down', .table, Keys(.keyD, meta: true)),
  openRow('Open the selected row as a Page', .table, Keys(.space)),
  openRowInNewTab(
    'Open the row as a Page in a new tab, or from its card',
    .table,
    Keys(.enter, meta: true),
  ),
  deleteRow(
    'Delete the selected row',
    .table,
    Keys(.backspace, meta: true),
    liquid: true,
  ),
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
    liquid: true,
  ),
  dismissQuestion('Dismiss', .question, Keys(.escape));

  const Command(this.label, this.area, this.keys, {this.liquid = false});

  const Command.unbound(this.label, this.area) : keys = null, liquid = false;

  final String label;
  final Area area;

  final Keys? keys;

  final bool liquid;
}

enum Profile(final String label) {
  liquidKey('Liquid key'),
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

String? reserved(Command command, Keys keys) {
  final menu = keys.withoutLiquid;
  final inMenu = keys.meta && _menuCommands.contains(command);
  for (final (area, reserved, use) in _reserved) {
    if (area == null
        ? reserved == menu
        : (inMenu || area == command.area) && reserved == keys) {
      return use;
    }
  }
  if (keys.liquid && keys.shift) return 'capitals';
  final typing = {
    Area.app,
    Area.input,
    Area.question,
    Area.page,
  }.contains(command.area);
  return typing && keys.types ? 'typing' : null;
}

final _reserved = <(Area?, Keys, String)>[
  for (final keys in Fixed.switchWorkspace.keys)
    (null, keys, 'switching Workspaces'),
  (null, const Keys(.keyQ, meta: true), 'Quit'),
  (null, const Keys(.keyH, meta: true), 'Hide'),
  (null, const Keys(.keyH, meta: true, alt: true), 'Hide Others'),
  (null, const Keys(.keyM, meta: true), 'Minimize'),
  (null, const Keys(.keyF, meta: true, control: true), 'Full Screen'),
  (null, const Keys(.keyC, meta: true), 'Copy'),
  (null, const Keys(.keyV, meta: true), 'Paste'),
  (null, const Keys(.keyV, meta: true, shift: true), 'Paste as Plain Text'),
  (null, const Keys(.keyX, meta: true), 'Cut'),
  (null, const Keys(.keyA, meta: true), 'Select All'),
  (null, const Keys(.keyZ, meta: true), 'Undo'),
  (null, const Keys(.keyZ, meta: true, shift: true), 'Redo'),
  for (final fixed in Fixed.values)
    for (final keys in fixed.keys) (fixed.area, keys, fixed.label),
];

@immutable
class const CustomProfile(
  final Profile base,
  final bool liquidKey,
  final Map<Command, List<Keys>> changes,
) {
  Map<Command, String> get _encoded => changes.map(
    (command, keys) =>
        MapEntry(command, keys.map((keys) => keys.encode()).join(' ')),
  );

  @override
  bool operator ==(Object other) =>
      other is CustomProfile &&
      other.base == base &&
      other.liquidKey == liquidKey &&
      mapEquals(other._encoded, _encoded);

  @override
  int get hashCode => Object.hash(base, liquidKey, changes.length);
}

@immutable
class const ShortcutSettings._(
  final Profile profile,
  final CustomProfile? custom,
) {
  factory ShortcutSettings.liquidKey() => const ._(.liquidKey, null);

  factory ShortcutSettings.standard() => const ._(.standard, null);

  CustomProfile? get _active => profile == .custom ? custom : null;

  Profile get base => _active?.base ?? profile;

  bool get liquidKey => _active?.liquidKey ?? profile == .liquidKey;

  Map<Command, List<Keys>> get changes => _active?.changes ?? const {};

  List<Keys> _defaults(Command command) =>
      _defaultKeys(command, liquidKey: liquidKey);

  static List<Keys> _defaultKeys(Command command, {required bool liquidKey}) =>
      [
        if (command.keys case final keys?) ...[
          if (command.liquid && liquidKey)
            Keys(
              keys.key,
              liquid: true,
              alt: keys.alt,
              shift: keys.shift,
              control: keys.control,
            ),
          keys,
        ],
      ];

  List<Keys> bindings(Command command) => [
    for (final keys in changes[command] ?? _defaults(command))
      if (liquidKey || !keys.liquid) keys,
  ];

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
      bindings(command).where((keys) => keys.meta && !keys.liquid).firstOrNull;

  bool changed(Command command) => changes.containsKey(command);

  String defaultLabel(Command command) =>
      _defaults(command).firstOrNull?.label ?? '';

  static bool _runsSame(
    Command command,
    Keys keys,
    Command other,
    Keys bound,
  ) =>
      (command.area == other.area && bound == keys) ||
      ((command.area == .app || other.area == .app) &&
          command.area != .terminal &&
          other.area != .terminal &&
          bound.meta &&
          bound.withoutLiquid == keys.withoutLiquid);

  List<Command> conflicts(Command command, Keys keys) => [
    for (final other in Command.values)
      if (other != command &&
          bindings(other)
              .any((bound) => _runsSame(command, keys, other, bound)))
        other,
  ];

  CustomProfile? get replaced => switch (custom) {
    final kept?
        when profile != .custom &&
            (kept.changes.isNotEmpty ||
                kept.liquidKey != (kept.base == .liquidKey)) =>
      kept,
    _ => null,
  };

  CustomProfile get _editable =>
      _active ?? CustomProfile(profile, liquidKey, const {});

  ShortcutSettings change(
    Command command,
    Keys? keys, {
    Iterable<Command> clear = const [],
  }) {
    final custom = _editable;
    final from = ShortcutSettings._(.custom, custom);
    final next = {...custom.changes};
    void put(Command command, List<Keys> list) {
      if (listEquals(list, from._defaults(command))) {
        next.remove(command);
      } else {
        next[command] = list;
      }
    }

    final on = from.withLiquidKey(true);
    final shown = from.bindings(command).firstOrNull;
    final rest = on
        .bindings(command)
        .where((other) => other != shown && other != keys);
    put(command, [?keys, ...rest]);
    if (keys != null) {
      for (final owner in clear) {
        put(owner, [
          ...on
              .bindings(owner)
              .where((bound) => !_runsSame(command, keys, owner, bound)),
        ]);
      }
    }
    return ._(.custom, CustomProfile(custom.base, custom.liquidKey, next));
  }

  ShortcutSettings reset(Command command) => switch (_active) {
    final custom? => ._(
      .custom,
      CustomProfile(
        custom.base,
        custom.liquidKey,
        {...custom.changes}..remove(command),
      ),
    ),
    null => this,
  };

  ShortcutSettings resetTaking(Command command) {
    final custom = _active;
    if (custom == null) return this;
    final on = withLiquidKey(true);
    final defaults = on._defaults(command);
    final changes = {...custom.changes}..remove(command);
    for (final other in Command.values) {
      if (other == command) continue;
      final bound = on.bindings(other);
      final kept = [
        for (final keys in bound)
          if (!defaults.any(
            (restored) => _runsSame(command, restored, other, keys),
          ))
            keys,
      ];
      if (kept.length == bound.length) continue;
      if (listEquals(kept, on._defaults(other))) {
        changes.remove(other);
      } else {
        changes[other] = kept;
      }
    }
    return ._(.custom, CustomProfile(custom.base, custom.liquidKey, changes));
  }

  ShortcutSettings resetAll() => switch (_active) {
    final custom? when custom.liquidKey == (custom.base == .liquidKey) => ._(
      custom.base,
      null,
    ),
    final custom? => ._(
      .custom,
      CustomProfile(custom.base, custom.liquidKey, const {}),
    ),
    null => this,
  };

  ShortcutSettings withLiquidKey(bool on) {
    final custom = _editable;
    return ._(.custom, CustomProfile(custom.base, on, custom.changes));
  }

  ShortcutSettings withoutLiquidKey() => switch (profile) {
    _ when !liquidKey => this,
    .liquidKey => ._(.standard, custom),
    _ => withLiquidKey(false),
  };

  ShortcutSettings choose(Profile profile) => switch (profile) {
    .custom => ._(.custom, custom ?? _editable),
    _ => ._(profile, custom),
  };

  Map<String, Object?> toJson() => {
    'version': 1,
    'profile': profile.name,
    if (custom case final custom?)
      'custom': {
        'base': custom.base.name,
        'liquidKey': custom.liquidKey,
        'changes': {
          for (final entry in custom.changes.entries)
            entry.key.name: [for (final keys in entry.value) keys.encode()],
        },
      },
  };

  static ShortcutSettings? fromJson(Map<String, Object?> json) {
    final profile = Profile.values.asNameMap()[json['profile']];
    if (json['version'] != 1 || profile == null) return null;
    final custom = _custom(json['custom']);
    if (profile == Profile.custom && custom == null) return null;
    return ._(profile, custom);
  }

  static CustomProfile? _custom(Object? json) {
    if (json is! Map<String, Object?>) return null;
    final base = Profile.values.asNameMap()[json['base']];
    final liquidKey = json['liquidKey'];
    if (base == null || base == Profile.custom || liquidKey is! bool) {
      return null;
    }
    final commands = Command.values.asNameMap();
    final changes = <Command, List<Keys>>{};
    if (json['changes'] case final Map<String, Object?> stored) {
      for (final MapEntry(:key, :value) in stored.entries) {
        final command = commands[key];
        if (command == null || value is! List) continue;
        final keys = value.map(Keys.decode).toList();
        if (keys.contains(null)) continue;
        changes[command] = keys.nonNulls.toSet().toList();
      }
    }
    return CustomProfile(base, liquidKey, _leaveTakenDefaultsUnbound(changes));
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
      final defaults = _defaultKeys(command, liquidKey: true);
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
      other.custom == custom;

  @override
  int get hashCode => Object.hash(profile, custom);
}

class const Keymap({super.key, required super.notifier, required super.child})
    extends InheritedNotifier<ValueListenable<ShortcutSettings>> {
  static ShortcutSettings of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<Keymap>()?.notifier?.value ??
      _standard;

  static final _standard = ShortcutSettings.standard();
}
