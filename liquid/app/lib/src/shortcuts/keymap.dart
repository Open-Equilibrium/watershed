import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

const liquidKey = LogicalKeyboardKey.f18;

final ShortcutActivator escapeKey = const Keys(LogicalKeyboardKey.escape)
    .activator;

@immutable
class Keys {
  const Keys(
    this.key, {
    this.liquid = false,
    this.meta = false,
    this.alt = false,
    this.shift = false,
    this.control = false,
  });

  final LogicalKeyboardKey key;
  final bool liquid;
  final bool meta;
  final bool alt;
  final bool shift;
  final bool control;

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

class _KeysActivator extends ShortcutActivator {
  const _KeysActivator(this.keys, {this.repeats = false});

  final Keys keys;
  final bool repeats;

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
      state.isControlPressed == keys.control;

  @override
  String debugDescribeKeys() => keys.label;
}

enum Area { app, input, question, diff, page, table, browser, terminal, files }

enum Fixed {
  newLine('New line', Area.input, '⇧⏎', [
    Keys(LogicalKeyboardKey.enter, shift: true),
  ]),
  newBlockOrLine('New block or line', Area.page, '⏎ ⇧⏎', [
    Keys(LogicalKeyboardKey.enter),
    Keys(LogicalKeyboardKey.enter, shift: true),
  ]),
  moveThroughOptions('Move through options', Area.question, '↑↓', [
    Keys(LogicalKeyboardKey.arrowUp),
    Keys(LogicalKeyboardKey.arrowDown),
  ]),
  previousOrNextFile('Previous or next file', Area.diff, '↑↓', [
    Keys(LogicalKeyboardKey.arrowUp),
    Keys(LogicalKeyboardKey.arrowDown),
  ]),
  foldFolder('Fold or unfold the folder', Area.diff, '←→', [
    Keys(LogicalKeyboardKey.arrowLeft),
    Keys(LogicalKeyboardKey.arrowRight),
  ]),
  previousOrNextHunk('Previous or next change', Area.diff, '⌥↑↓', [
    Keys(LogicalKeyboardKey.arrowUp, alt: true),
    Keys(LogicalKeyboardKey.arrowDown, alt: true),
  ]),
  unifiedOrSplit('Unified or split', Area.diff, 'U', [
    Keys(LogicalKeyboardKey.keyU),
  ], repeats: false),
  hideWhitespace('Hide or show whitespace changes', Area.diff, 'W', [
    Keys(LogicalKeyboardKey.keyW),
  ], repeats: false),
  turnMenu('Choose the turn', Area.diff, 'T', [
    Keys(LogicalKeyboardKey.keyT),
  ], repeats: false),
  addLink('Add or edit a link', Area.page, '⌘K', [
    Keys(LogicalKeyboardKey.keyK, meta: true),
  ], repeats: false),
  findInDocument('Find in the document', Area.page, '⌘F', [
    Keys(LogicalKeyboardKey.keyF, meta: true),
  ], repeats: false),
  clearFormatting('Clear formatting', Area.page, '⌘\\', [
    Keys(LogicalKeyboardKey.backslash, meta: true),
  ], repeats: false),
  deleteBlock('Delete the selected Block', Area.page, '⌫', [
    Keys(LogicalKeyboardKey.backspace),
    Keys(LogicalKeyboardKey.delete),
  ], repeats: false),
  browserZoomIn('Zoom in', Area.browser, '⌘=', [
    Keys(LogicalKeyboardKey.equal, meta: true),
    Keys(LogicalKeyboardKey.equal, meta: true, shift: true),
  ], repeats: false),
  browserZoomOut('Zoom out', Area.browser, '⌘-', [
    Keys(LogicalKeyboardKey.minus, meta: true),
  ], repeats: false),
  browserResetZoom('Reset zoom', Area.browser, '⌘0', [
    Keys(LogicalKeyboardKey.digit0, meta: true),
  ], repeats: false),
  browserFind('Find on page', Area.browser, '⌘F', [
    Keys(LogicalKeyboardKey.keyF, meta: true),
  ], repeats: false),
  browserReload('Refresh', Area.browser, '⌘R', [
    Keys(LogicalKeyboardKey.keyR, meta: true),
  ], repeats: false),
  findInFile('Find in file', Area.files, '⌘F', [
    Keys(LogicalKeyboardKey.keyF, meta: true),
  ], repeats: false),
  findInTerminal('Find in terminal', Area.terminal, '⌘F', [
    Keys(LogicalKeyboardKey.keyF, meta: true),
  ], repeats: false),
  nextOrPreviousTab('Next or previous tab', Area.app, '⌃⇥ ⌃⇧⇥', [
    Keys(LogicalKeyboardKey.tab, control: true),
    Keys(LogicalKeyboardKey.tab, control: true, shift: true),
  ]),
  switchWorkspace('Switch to a Workspace', Area.app, '⌥⌘1–⌥⌘9', [
    Keys(LogicalKeyboardKey.digit1, meta: true, alt: true),
    Keys(LogicalKeyboardKey.digit2, meta: true, alt: true),
    Keys(LogicalKeyboardKey.digit3, meta: true, alt: true),
    Keys(LogicalKeyboardKey.digit4, meta: true, alt: true),
    Keys(LogicalKeyboardKey.digit5, meta: true, alt: true),
    Keys(LogicalKeyboardKey.digit6, meta: true, alt: true),
    Keys(LogicalKeyboardKey.digit7, meta: true, alt: true),
    Keys(LogicalKeyboardKey.digit8, meta: true, alt: true),
    Keys(LogicalKeyboardKey.digit9, meta: true, alt: true),
  ], repeats: false),
  jumpToThread('Jump to a thread', Area.app, '⌘1–⌘9', [
    Keys(LogicalKeyboardKey.digit1, meta: true),
    Keys(LogicalKeyboardKey.digit2, meta: true),
    Keys(LogicalKeyboardKey.digit3, meta: true),
    Keys(LogicalKeyboardKey.digit4, meta: true),
    Keys(LogicalKeyboardKey.digit5, meta: true),
    Keys(LogicalKeyboardKey.digit6, meta: true),
    Keys(LogicalKeyboardKey.digit7, meta: true),
    Keys(LogicalKeyboardKey.digit8, meta: true),
    Keys(LogicalKeyboardKey.digit9, meta: true),
  ], repeats: false);

  const Fixed(
    this.label,
    this.area,
    this.display,
    this.keys, {
    this.repeats = true,
  });

  final String label;
  final Area area;

  final String display;
  final List<Keys> keys;

  final bool repeats;

  Map<ShortcutActivator, VoidCallback> bind(List<VoidCallback> actions) {
    assert(actions.length == keys.length, '$name binds ${keys.length} keys');
    return {
      for (final (index, keys) in this.keys.indexed)
        repeats ? keys.repeating : keys.activator: actions[index],
    };
  }
}

enum Command {
  newSession(
    'New thread',
    Area.app,
    Keys(LogicalKeyboardKey.keyN, meta: true),
    liquid: true,
  ),
  newBuiltInThread(
    'New thread with Tide',
    Area.app,
    Keys(LogicalKeyboardKey.keyN, meta: true, alt: true),
    liquid: true,
  ),
  newPage(
    'New Page',
    Area.app,
    Keys(LogicalKeyboardKey.keyN, meta: true, shift: true),
  ),
  newTab(
    'New tab',
    Area.app,
    Keys(LogicalKeyboardKey.keyT, meta: true),
    liquid: true,
  ),
  closeTab('Close tab', Area.app, Keys(LogicalKeyboardKey.keyW, meta: true)),
  reopenTab(
    'Reopen closed tab',
    Area.app,
    Keys(LogicalKeyboardKey.keyT, meta: true, shift: true),
  ),
  nextTab(
    'Next tab',
    Area.app,
    Keys(LogicalKeyboardKey.arrowRight, meta: true, alt: true),
  ),
  previousTab(
    'Previous tab',
    Area.app,
    Keys(LogicalKeyboardKey.arrowLeft, meta: true, alt: true),
  ),
  previousThread(
    'Previous thread',
    Area.app,
    Keys(LogicalKeyboardKey.bracketLeft, meta: true, shift: true),
  ),
  nextThread(
    'Next thread',
    Area.app,
    Keys(LogicalKeyboardKey.bracketRight, meta: true, shift: true),
  ),
  goBack('Go back', Area.app, Keys(LogicalKeyboardKey.bracketLeft, meta: true)),
  goForward(
    'Go forward',
    Area.app,
    Keys(LogicalKeyboardKey.bracketRight, meta: true),
  ),
  nextRecentThread.unbound('Next recent thread', Area.app),
  previousRecentThread.unbound('Previous recent thread', Area.app),
  previousTurn.unbound('Previous turn', Area.app),
  nextTurn.unbound('Next turn', Area.app),
  toggleRead.unbound('Mark the thread read or unread', Area.app),
  nextArea('Focus the next area', Area.app, Keys(LogicalKeyboardKey.f6)),
  previousArea(
    'Focus the previous area',
    Area.app,
    Keys(LogicalKeyboardKey.f6, shift: true),
  ),
  openInEditor(
    'Open in your editor',
    Area.app,
    Keys(LogicalKeyboardKey.keyO, meta: true),
  ),
  settings('Settings…', Area.app, Keys(LogicalKeyboardKey.comma, meta: true)),
  commandCenter(
    'Command Center',
    Area.app,
    Keys(LogicalKeyboardKey.keyK, meta: true),
    liquid: true,
  ),
  diff(
    'Diff',
    Area.app,
    Keys(LogicalKeyboardKey.keyD, meta: true),
    liquid: true,
  ),
  terminal(
    'Terminal',
    Area.app,
    Keys(LogicalKeyboardKey.keyJ, meta: true),
    liquid: true,
  ),
  browser(
    'Browser',
    Area.app,
    Keys(LogicalKeyboardKey.keyJ, meta: true, shift: true),
  ),
  usage(
    'Usage',
    Area.app,
    Keys(LogicalKeyboardKey.keyU, meta: true),
    liquid: true,
  ),
  sessionDetails(
    'Thread details',
    Area.app,
    Keys(LogicalKeyboardKey.keyB, meta: true, shift: true),
  ),
  pinThread(
    'Pin or unpin the thread',
    Area.app,
    Keys(LogicalKeyboardKey.keyP, meta: true, shift: true),
  ),
  settleThread(
    'Settle or un-settle the thread',
    Area.app,
    Keys(LogicalKeyboardKey.keyS, meta: true, shift: true),
  ),
  copyReference(
    'Copy thread reference',
    Area.app,
    Keys(LogicalKeyboardKey.keyC, meta: true, shift: true),
  ),
  toggleSidebar(
    'Show or hide the sidebar',
    Area.app,
    Keys(LogicalKeyboardKey.keyS, meta: true, control: true),
    liquid: true,
  ),
  rightPanel(
    'Right panel',
    Area.app,
    Keys(LogicalKeyboardKey.keyB, meta: true, alt: true),
    liquid: true,
  ),
  splitTerminal(
    'Split terminal horizontally',
    Area.terminal,
    Keys(LogicalKeyboardKey.keyD, meta: true),
  ),
  splitTerminalVertically(
    'Split terminal vertically',
    Area.terminal,
    Keys(LogicalKeyboardKey.keyD, meta: true, shift: true),
  ),
  newTerminal(
    'New terminal',
    Area.terminal,
    Keys(LogicalKeyboardKey.keyN, meta: true),
  ),
  addPanelSurface.unbound('Add panel surface', Area.app),
  maximizePanel(
    'Maximize or restore the right panel',
    Area.app,
    Keys(LogicalKeyboardKey.keyE, meta: true, alt: true),
  ),
  focusInput(
    'Focus input',
    Area.app,
    Keys(LogicalKeyboardKey.keyL, meta: true),
    liquid: true,
  ),
  findInThread(
    'Find in the thread',
    Area.app,
    Keys(LogicalKeyboardKey.keyF, meta: true),
    liquid: true,
  ),
  filePicker(
    'File picker',
    Area.app,
    Keys(LogicalKeyboardKey.keyP, meta: true),
    liquid: true,
  ),
  projectSearch(
    'Project search',
    Area.app,
    Keys(LogicalKeyboardKey.keyF, meta: true, shift: true),
  ),
  chooseModel(
    'Choose the model',
    Area.app,
    Keys(LogicalKeyboardKey.keyM, meta: true, shift: true),
  ),
  chooseEffort(
    'Choose the effort',
    Area.app,
    Keys(LogicalKeyboardKey.keyE, meta: true, shift: true),
  ),
  choosePermissions(
    'Choose the permissions',
    Area.app,
    Keys(LogicalKeyboardKey.keyA, meta: true, shift: true),
  ),
  chooseWorkspace(
    'Choose the checkout or a new worktree',
    Area.app,
    Keys(LogicalKeyboardKey.keyX, meta: true, shift: true),
  ),
  chooseBranch(
    'Choose the branch',
    Area.app,
    Keys(LogicalKeyboardKey.keyG, meta: true, shift: true),
  ),
  chooseHost(
    'Choose the agent host',
    Area.app,
    Keys(LogicalKeyboardKey.keyH, meta: true, shift: true),
  ),
  dismissNotice(
    'Dismiss a notification',
    Area.app,
    Keys(LogicalKeyboardKey.escape),
  ),
  send(
    'Send, or steer a running agent',
    Area.input,
    Keys(LogicalKeyboardKey.enter),
  ),
  queue(
    'Queue, or send and move on',
    Area.input,
    Keys(LogicalKeyboardKey.enter, meta: true),
  ),
  sendInNewThread(
    'Send and start a new thread',
    Area.input,
    Keys(LogicalKeyboardKey.enter, meta: true, alt: true),
  ),
  stash(
    'Stash the prompt, or open the stash',
    Area.input,
    Keys(LogicalKeyboardKey.keyS, meta: true),
  ),
  steerQueued(
    'Send the queued message now',
    Area.input,
    Keys(LogicalKeyboardKey.enter, meta: true, shift: true),
  ),
  editQueued(
    'Edit the last queued message',
    Area.input,
    Keys(LogicalKeyboardKey.arrowUp, alt: true),
  ),
  toggleToDo(
    'Tick or untick a to-do',
    Area.page,
    Keys(LogicalKeyboardKey.enter, meta: true),
    liquid: true,
  ),
  insertRowBelow(
    'Insert a row below',
    Area.table,
    Keys(LogicalKeyboardKey.enter, shift: true),
  ),
  openRow(
    'Open the selected row as a Page',
    Area.table,
    Keys(LogicalKeyboardKey.space),
  ),
  openRowInNewTab(
    'Open the row as a Page in a new tab, or from its card',
    Area.table,
    Keys(LogicalKeyboardKey.enter, meta: true),
  ),
  deleteRow(
    'Delete the selected row',
    Area.table,
    Keys(LogicalKeyboardKey.backspace, meta: true),
    liquid: true,
  ),
  moveBlockUp(
    'Move the selected Block up',
    Area.page,
    Keys(LogicalKeyboardKey.arrowUp, meta: true, shift: true),
  ),
  moveBlockDown(
    'Move the selected Block down',
    Area.page,
    Keys(LogicalKeyboardKey.arrowDown, meta: true, shift: true),
  ),
  stop('Stop the run', Area.input, Keys(LogicalKeyboardKey.escape)),
  answer('Answer, or confirm', Area.question, Keys(LogicalKeyboardKey.enter)),
  answerEditor(
    'Answer an editor question',
    Area.question,
    Keys(LogicalKeyboardKey.enter, meta: true),
    liquid: true,
  ),
  dismissQuestion('Dismiss', Area.question, Keys(LogicalKeyboardKey.escape));

  const Command(this.label, this.area, this.keys, {this.liquid = false});

  const Command.unbound(this.label, this.area) : keys = null, liquid = false;

  final String label;
  final Area area;

  final Keys? keys;

  final bool liquid;
}

enum Profile {
  liquidKey('Liquid key'),
  standard('Standard'),
  custom('Custom');

  const Profile(this.label);

  final String label;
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
  (null, const Keys(LogicalKeyboardKey.keyQ, meta: true), 'Quit'),
  (null, const Keys(LogicalKeyboardKey.keyH, meta: true), 'Hide'),
  (
    null,
    const Keys(LogicalKeyboardKey.keyH, meta: true, alt: true),
    'Hide Others',
  ),
  (null, const Keys(LogicalKeyboardKey.keyM, meta: true), 'Minimize'),
  (
    null,
    const Keys(LogicalKeyboardKey.keyF, meta: true, control: true),
    'Full Screen',
  ),
  (null, const Keys(LogicalKeyboardKey.keyC, meta: true), 'Copy'),
  (null, const Keys(LogicalKeyboardKey.keyV, meta: true), 'Paste'),
  (null, const Keys(LogicalKeyboardKey.keyX, meta: true), 'Cut'),
  (null, const Keys(LogicalKeyboardKey.keyA, meta: true), 'Select All'),
  (null, const Keys(LogicalKeyboardKey.keyZ, meta: true), 'Undo'),
  (null, const Keys(LogicalKeyboardKey.keyZ, meta: true, shift: true), 'Redo'),
  for (final fixed in Fixed.values)
    for (final keys in fixed.keys) (fixed.area, keys, fixed.label),
];

@immutable
class CustomProfile {
  const CustomProfile(this.base, this.liquidKey, this.changes);

  final Profile base;
  final bool liquidKey;
  final Map<Command, List<Keys>> changes;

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
class ShortcutSettings {
  const ShortcutSettings._(this.profile, this.custom);

  factory ShortcutSettings.liquidKey() =>
      const ShortcutSettings._(Profile.liquidKey, null);

  factory ShortcutSettings.standard() =>
      const ShortcutSettings._(Profile.standard, null);

  final Profile profile;

  final CustomProfile? custom;

  CustomProfile? get _active => profile == Profile.custom ? custom : null;

  Profile get base => _active?.base ?? profile;

  bool get liquidKey => _active?.liquidKey ?? profile == Profile.liquidKey;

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

  bool pressed(KeyEvent event, Command command) => bindings(command)
      .any((keys) => keys.activator.accepts(event, HardwareKeyboard.instance));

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
      ((command.area == Area.app || other.area == Area.app) &&
          command.area != Area.terminal &&
          other.area != Area.terminal &&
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
        when profile != Profile.custom &&
            (kept.changes.isNotEmpty ||
                kept.liquidKey != (kept.base == Profile.liquidKey)) =>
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
    final from = ShortcutSettings._(Profile.custom, custom);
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
    return ShortcutSettings._(
      Profile.custom,
      CustomProfile(custom.base, custom.liquidKey, next),
    );
  }

  ShortcutSettings reset(Command command) => switch (_active) {
    final custom? => ShortcutSettings._(
      Profile.custom,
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
    return ShortcutSettings._(
      Profile.custom,
      CustomProfile(custom.base, custom.liquidKey, changes),
    );
  }

  ShortcutSettings resetAll() => switch (_active) {
    final custom? when custom.liquidKey == (custom.base == Profile.liquidKey) =>
      ShortcutSettings._(custom.base, null),
    final custom? => ShortcutSettings._(
      Profile.custom,
      CustomProfile(custom.base, custom.liquidKey, const {}),
    ),
    null => this,
  };

  ShortcutSettings withLiquidKey(bool on) {
    final custom = _editable;
    return ShortcutSettings._(
      Profile.custom,
      CustomProfile(custom.base, on, custom.changes),
    );
  }

  ShortcutSettings withoutLiquidKey() => switch (profile) {
    _ when !liquidKey => this,
    Profile.liquidKey => ShortcutSettings._(Profile.standard, custom),
    _ => withLiquidKey(false),
  };

  ShortcutSettings choose(Profile profile) => switch (profile) {
    Profile.custom => ShortcutSettings._(Profile.custom, custom ?? _editable),
    _ => ShortcutSettings._(profile, custom),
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
    return ShortcutSettings._(profile, custom);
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

class Keymap extends InheritedNotifier<ValueListenable<ShortcutSettings>> {
  const Keymap({super.key, required super.notifier, required super.child});

  static ShortcutSettings of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<Keymap>()?.notifier?.value ??
      _standard;

  static final _standard = ShortcutSettings.standard();
}
