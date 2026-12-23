import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/session.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const modelPickerGroup = 'model picker';

const _reasoningIds = {
  'reasoningEffort',
  'effort',
  'reasoning',
  'variant',
  'reasoning_effort',
  'thinking_level',
  'thought_level',
  'thinking',
};

const _defaultVariant = 't3:default';

enum ModelSpeed() {
  fast,
  ultrafast,
}

extension ModelOptionTraits on BridgeModelOption {
  bool get isReasoning =>
      (!toggle && role == 'reasoning') || _reasoningIds.contains(id);

  bool get _isSpeed => id == (toggle ? 'fastMode' : 'serviceTier');

  bool get _isUltracode => toggle && id == 'ultracode';

  String labelAt(int index) {
    final label = labels[index];
    return isReasoning && label == choices[index] && label.isNotEmpty
        ? '${label[0].toUpperCase()}${label.substring(1)}'
        : label;
  }

  String? valueIn(BridgeModelChoice choice) {
    final at = choice.optionIds.indexOf(id);
    final chosen = at < 0 ? null : choice.values[at];
    if (chosen != null && (toggle || choices.contains(chosen))) return chosen;
    if (id == 'variant' && choices.contains(_defaultVariant)) {
      return _defaultVariant;
    }
    return current ?? default_;
  }

  bool onIn(BridgeModelChoice choice) => valueIn(choice) == 'true';

  String? labelIn(BridgeModelChoice choice) {
    final at = choices.indexOf(valueIn(choice) ?? '');
    return at < 0 ? null : labelAt(at);
  }

  ModelSpeed? speedAt(int index) => switch (choices[index]) {
    'default' => null,
    'ultrafast' => .ultrafast,
    'fast' || 'priority' => .fast,
    _ => switch (labels[index]) {
      'Fast' => .fast,
      'Ultrafast' => .ultrafast,
      _ => null,
    },
  };

  BridgeModelChoice picked(BridgeModelChoice choice, String value) {
    final values = {
      for (final (index, id) in choice.optionIds.indexed)
        id: choice.values[index],
      id: value,
    };
    return BridgeModelChoice(
      instance: choice.instance,
      model: choice.model,
      optionIds: [...values.keys],
      values: [...values.values],
      toggleIds: {...choice.toggleIds, if (toggle) id}.toList(),
    );
  }
}

extension ModelTraits on BridgeModel {
  String get chipName => shortName ?? name;

  BridgeModelOption? _option(bool Function(BridgeModelOption option) test) =>
      options.where(test).firstOrNull;

  BridgeModelOption? get reasoning =>
      _option((option) => option.isReasoning && !option.toggle) ??
      _option((option) => option.isReasoning);

  BridgeModelOption? get speed =>
      _option((option) => option._isSpeed && !option.toggle) ??
      _option((option) => option._isSpeed);

  BridgeModelOption? get ultracode => _option((option) => option._isUltracode);

  List<BridgeModelOption> get otherOptions {
    final rest = [
      for (final option in options)
        if (!option._isSpeed && !option._isUltracode && option != reasoning)
          option,
    ];
    return [
      ...rest.where((option) => !option.toggle),
      ...rest.where((option) => option.toggle),
    ];
  }
}

class const SpeedBolt(final ModelSpeed speed, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final bolt = Icon(LucideIcons.zap, size: 12, color: context.ws.textMuted);
    return speed == .fast
        ? bolt
        : SizedBox(
            width: 15,
            height: 12,
            child: Stack(
              children: [
                bolt,
                Positioned(left: 3, child: bolt),
              ],
            ),
          );
  }
}

class const ModelTraitsLabel({
  super.key,
  required final BridgeModel model,
  required final BridgeModelChoice choice,
}) extends StatelessWidget {
  static const _maxWidth = 96.0;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final reasoning = model.reasoning;
    final word = reasoning == null
        ? null
        : reasoning.toggle
        ? '${reasoning.label} ${reasoning.onIn(choice) ? 'On' : 'Off'}'
        : reasoning.labelIn(choice);
    final speed = switch (model.speed) {
      null => null,
      final option when option.toggle =>
        option.onIn(choice) ? ModelSpeed.fast : null,
      final option => switch (option.choices.indexOf(
        option.valueIn(choice) ?? '',
      )) {
        < 0 => null,
        final at => option.speedAt(at),
      },
    };
    final window = model.options
        .where((option) => option.id == 'contextWindow' && !option.toggle)
        .firstOrNull
        ?.labelIn(choice);
    Widget text(String shown, double size) => ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: _maxWidth),
      child: Text(
        shown,
        maxLines: 1,
        overflow: .ellipsis,
        style: TextStyle(color: ws.textFaint, fontSize: size),
      ),
    );
    return Row(
      mainAxisSize: .min,
      spacing: WsMetrics.space2,
      children: [
        if (word != null) text(word, WsMetrics.fsCompact),
        if (speed != null) SpeedBolt(speed),
        if (model.ultracode?.onIn(choice) ?? false)
          Icon(LucideIcons.workflow, size: 12, color: ws.textMuted),
        if (window != null) text(window, WsMetrics.fsSmall),
      ],
    );
  }
}

class const ModelOptionsColumn({
  super.key,
  required final BridgeModel? model,
  required final BridgeModelChoice? choice,
  required final ValueChanged<BridgeModelChoice> onChanged,
  required final VoidCallback onLeave,
}) extends StatefulWidget {
  @override
  State<ModelOptionsColumn> createState() => ModelOptionsColumnState();
}

class ModelOptionsColumnState() extends State<ModelOptionsColumn> {
  static const headerHeight = 44.0;

  final _nodes = <String, FocusNode>{};
  final _menus = <String, GlobalKey<MenuButtonState<String>>>{};

  @override
  void dispose() {
    for (final node in _nodes.values) {
      node.dispose();
    }
    super.dispose();
  }

  FocusNode _node(String row, {required bool stop}) =>
      _nodes.putIfAbsent(row, () => FocusNode(debugLabel: row))
        ..skipTraversal = !stop;

  List<(String, String)> get _levels {
    final option = widget.model?.reasoning;
    if (option == null) return const [];
    return option.toggle
        ? const [('true', 'On'), ('false', 'Off')]
        : [
            for (final (index, id) in option.choices.indexed)
              (id, option.labelAt(index)),
          ];
  }

  String? get _level {
    final option = widget.model?.reasoning;
    final choice = widget.choice;
    if (option == null || choice == null) return null;
    final value = option.valueIn(choice);
    final levels = _levels;
    return option.toggle
        ? (value == 'true' ? 'true' : 'false')
        : levels.any((level) => level.$1 == value)
        ? value
        : levels.firstOrNull?.$1;
  }

  List<BridgeModelOption> get _others =>
      widget.choice == null ? const [] : widget.model?.otherOptions ?? const [];

  List<String> get _rows => [
    for (final (id, _) in _levels) 'level $id',
    for (final option in _others) 'option ${option.id}',
  ];

  bool focusLevels({bool orOptions = false}) {
    final level = _level;
    final row = level != null
        ? 'level $level'
        : orOptions
        ? _rows.firstOrNull
        : null;
    if (row == null) return false;
    _focus(row);
    return true;
  }

  void _focus(String row) {
    final node = _nodes[row];
    if (node == null) return;
    node.requestFocus();
    if (node.context case final context?) {
      Scrollable.ensureVisible(context, alignmentPolicy: .keepVisibleAtEnd);
      Scrollable.ensureVisible(context, alignmentPolicy: .keepVisibleAtStart);
    }
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent) return .ignored;
    final rows = _rows;
    final at = rows.indexWhere((row) => _nodes[row]?.hasPrimaryFocus ?? false);
    if (at < 0) return .ignored;
    switch (event.logicalKey) {
      case .arrowDown:
        _focus(rows[(at + 1).clamp(0, rows.length - 1)]);
      case .arrowUp:
        _focus(rows[(at - 1).clamp(0, rows.length - 1)]);
      case .arrowLeft:
        widget.onLeave();
      case .arrowRight:
        _menus[rows[at]]?.currentState?.show();
      default:
        final typed = event.character?.trim().toLowerCase() ?? '';
        final keyboard = HardwareKeyboard.instance;
        if (typed.length != 1 ||
            keyboard.isControlPressed ||
            keyboard.isAltPressed ||
            keyboard.isMetaPressed) {
          return .ignored;
        }
        final levels = _levels;
        for (var step = 1; step <= rows.length; step++) {
          final next = (at + step) % rows.length;
          if (next < levels.length &&
              levels[next].$2.toLowerCase().startsWith(typed)) {
            _focus(rows[next]);
            return .handled;
          }
        }
        return .ignored;
    }
    return .handled;
  }

  Widget _header(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: headerHeight,
      margin: const .symmetric(horizontal: WsMetrics.space4),
      decoration: ruledBox(ws),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          Text(
            widget.model?.reasoning?.label ??
                (_others.isEmpty ? 'Effort' : 'Options'),
            style: compactStyle(ws.textMuted),
          ),
          Expanded(
            child: Text(
              widget.model?.chipName ?? '',
              textAlign: .end,
              maxLines: 1,
              overflow: .ellipsis,
              style: smallStyle(ws.textMuted),
            ),
          ),
        ],
      ),
    );
  }

  Widget _levelRow(
    BuildContext context,
    BridgeModelOption option,
    BridgeModelChoice choice,
    (String, String) level,
  ) {
    final ws = context.ws;
    final (id, label) = level;
    final selected = option.toggle
        ? option.onIn(choice) == (id == 'true')
        : option.valueIn(choice) == id;
    final at = option.choices.indexOf(id);
    final description = at < 0
        ? ''
        : option.descriptions.elementAtOrNull(at) ?? '';
    final row = Semantics(
      inMutuallyExclusiveGroup: true,
      checked: selected,
      child: _OptionRow(
        key: Key('level $id'),
        focusNode: _node('level $id', stop: id == _level),
        onTap: () => widget.onChanged(option.picked(choice, id)),
        child: Row(
          spacing: WsMetrics.space3,
          children: [
            Expanded(child: Text(label, style: compactStyle(ws.text))),
            if (selected)
              Icon(LucideIcons.check, size: WsMetrics.iconSm, color: ws.accent)
            else if (option.default_ == id)
              const _DefaultMark(),
          ],
        ),
      ),
    );
    return description.isEmpty
        ? row
        : Tooltip(message: description, child: row);
  }

  Widget _optionRow(BridgeModelOption option, BridgeModelChoice choice) {
    final row = 'option ${option.id}';
    final node = _node(row, stop: _levels.isEmpty && option == _others.first);
    if (option.toggle) {
      final on = option.onIn(choice);
      void toggle() => widget.onChanged(option.picked(choice, '${!on}'));
      return Semantics(
        toggled: on,
        child: _OptionRow(
          key: Key(row),
          focusNode: node,
          onTap: toggle,
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              Expanded(child: _NamedValue(option.label, on ? 'On' : 'Off')),
              ExcludeFocus(
                child: SizedBox(
                  width: 28,
                  height: 18,
                  child: FittedBox(
                    child: Switch(
                      value: on,
                      onChanged: (_) => toggle(),
                      activeTrackColor: context.ws.accent,
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      );
    }
    final value = option.valueIn(choice);
    return MenuButton<String>(
      key: _menus.putIfAbsent(row, GlobalKey.new),
      group: modelPickerGroup,
      beside: true,
      fromChecked: true,
      width: 288,
      onSelected: (next) => widget.onChanged(option.picked(choice, next)),
      entries: (choose) => [
        for (final (index, id) in option.choices.indexed)
          MenuRow(
            label: option.labelAt(index),
            description: switch (option.descriptions.elementAtOrNull(index)) {
              null || '' => null,
              final description => description,
            },
            wrap: true,
            checked: id == value,
            trailing: option.default_ == id ? const _DefaultMark() : null,
            onTap: () => choose(id),
          ),
      ],
      trigger: (open) => _OptionRow(
        key: Key(row),
        focusNode: node,
        onTap: open,
        child: Row(
          spacing: WsMetrics.space2,
          children: [
            Expanded(
              child: _NamedValue(option.label, option.labelIn(choice) ?? ''),
            ),
            Icon(
              LucideIcons.chevronRight,
              size: WsMetrics.iconSm,
              color: context.ws.textMuted,
            ),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final choice = widget.choice;
    final reasoning = widget.model?.reasoning;
    final others = _others;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        _header(context),
        Expanded(
          child: Focus(
            canRequestFocus: false,
            skipTraversal: true,
            onKeyEvent: _key,
            child: SingleChildScrollView(
              padding: const .all(WsMetrics.space2),
              child: Column(
                crossAxisAlignment: .stretch,
                spacing: 2,
                children: [
                  if (reasoning != null && choice != null)
                    for (final level in _levels)
                      _levelRow(context, reasoning, choice, level),
                  if (reasoning != null && others.isNotEmpty)
                    Divider(height: 9, thickness: 1, color: ws.border),
                  if (choice != null)
                    for (final option in others) _optionRow(option, choice),
                  if (choice == null || (reasoning == null && others.isEmpty))
                    Padding(
                      padding: const .all(WsMetrics.space3),
                      child: Text(
                        'No effort levels',
                        style: compactStyle(ws.textMuted),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class const _DefaultMark() extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      Text('Default', style: smallStyle(context.ws.textFaint));
}

class const _NamedValue(final String name, final String value)
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .start,
      children: [
        Text(name, style: smallStyle(ws.textMuted)),
        Text(value, style: compactStyle(ws.text)),
      ],
    );
  }
}

class const _OptionRow({
  super.key,
  required final FocusNode focusNode,
  required final VoidCallback? onTap,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Shortcuts(
      shortcuts: activateKeys,
      child: InkWell(
        focusNode: focusNode,
        focusColor: ws.glassHighlight,
        hoverColor: ws.glassHighlight,
        borderRadius: .circular(WsMetrics.radius),
        onTap: onTap,
        child: Container(
          constraints: const BoxConstraints(minHeight: WsMetrics.rowMenu),
          alignment: .centerLeft,
          padding: const .symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space1,
          ),
          child: child,
        ),
      ),
    );
  }
}

class const ModelPickerFooter({
  super.key,
  required final BridgeModel? model,
  required final BridgeModelChoice? choice,
  required final ValueChanged<BridgeModelChoice> onChanged,
  final Widget? permissions,
}) extends StatelessWidget {
  List<Widget> _speed(BridgeModelOption option, BridgeModelChoice choice) {
    final value = option.valueIn(choice);
    void pick(String next) => onChanged(option.picked(choice, next));
    if (option.toggle) {
      return [
        for (final on in const [false, true])
          _Segment(
            label: on ? 'Fast' : 'Standard',
            icon: on ? const SpeedBolt(.fast) : null,
            selected: on == (value == 'true'),
            onTap: () => pick('$on'),
          ),
      ];
    }
    return [
      for (final (index, id) in option.choices.indexed)
        _Segment(
          label: option.labels[index],
          description: option.descriptions.elementAtOrNull(index) ?? '',
          icon: switch (option.speedAt(index)) {
            null => null,
            final speed => SpeedBolt(speed),
          },
          selected: id == value,
          onTap: () => pick(id),
        ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final choice = this.choice;
    final speed = model?.speed;
    final ultracode = model?.ultracode;
    final controls = [
      if (speed != null && choice != null)
        Semantics(
          label: speed.label,
          child: _SegmentGroup(_speed(speed, choice)),
        ),
      if (ultracode != null && choice != null)
        _SegmentGroup([
          _Segment(
            label: ultracode.label,
            icon: Icon(LucideIcons.workflow, size: 12, color: ws.textMuted),
            selected: ultracode.onIn(choice),
            onTap: () => onChanged(
              ultracode.picked(choice, '${!ultracode.onIn(choice)}'),
            ),
          ),
        ]),
    ];
    if (controls.isEmpty && permissions == null) return const SizedBox.shrink();
    return Container(
      padding: const .symmetric(
        horizontal: WsMetrics.space4,
        vertical: WsMetrics.space3,
      ),
      decoration: BoxDecoration(
        color: ws.subtle,
        border: Border(top: BorderSide(color: ws.border)),
      ),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          Expanded(
            child: Wrap(
              spacing: WsMetrics.space3,
              runSpacing: WsMetrics.space2,
              children: controls,
            ),
          ),
          ?permissions,
        ],
      ),
    );
  }
}

class const _SegmentGroup(final List<Widget> children) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    padding: const .all(2),
    decoration: roundedBox(context.ws.glassHighlight),
    child: Wrap(children: children),
  );
}

class const _Segment({
  required final String label,
  required final bool selected,
  required final VoidCallback onTap,
  final Widget? icon,
  final String description = '',
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final segment = Semantics(
      selected: selected,
      button: true,
      child: Shortcuts(
        shortcuts: activateKeys,
        child: InkWell(
          key: Key('segment $label'),
          borderRadius: .circular(WsMetrics.radius),
          focusColor: ws.glassHighlightRim,
          onTap: onTap,
          child: Container(
            constraints: const BoxConstraints(minHeight: 24),
            padding: const .symmetric(horizontal: WsMetrics.space3),
            decoration: selected ? roundedBox(ws.glassHighlightRim) : null,
            child: Row(
              mainAxisSize: .min,
              spacing: WsMetrics.space1,
              children: [
                ?icon,
                Flexible(
                  child: Text(
                    label,
                    style: smallStyle(selected ? ws.text : ws.textMuted),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    return description.isEmpty
        ? segment
        : Tooltip(message: description, child: segment);
  }
}
