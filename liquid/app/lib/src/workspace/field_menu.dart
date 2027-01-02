import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../finishing.dart';
import '../confirm.dart';
import '../controls.dart';
import '../menu.dart';
import '../owns.dart';
import '../pasted_keys/name_text.dart';
import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_review.dart';
import 'cell_values.dart';
import 'field_panel.dart';
import 'formula_field.dart';
import 'formula_text.dart';
import 'menu_field.dart';
import 'pending_values.dart';
import 'workspace_state.dart';
import 'row_id.dart';
import 'several_values.dart';

enum _Open() {
  kind,
  format,
  options,
}

final _numbered = RegExp(r'^Column \d+$');

const _currencies = ['USD', 'EUR', 'GBP'];

class const FieldMenu({
  super.key,
  required final String table,
  required final BridgeField field,
  required final TextEditingController name,
  required final void Function({bool drop}) onClose,
  required final VoidCallback onDelete,
  required final VoidCallback onSelect,
  required final Future<bool> Function(
    BridgeOption option,
    String name,
    int color,
  )
  onOption,
  required final Future<bool> Function(String) onAddOption,
  required final void Function(BridgeOption option) onRemoveOption,
  required final ValueChanged<ShownKind> onKind,
  required final ValueChanged<BridgeNumberFormat> onFormat,
  required final Future<void> Function(String prefix) onPrefix,
  required final ValueChanged<bool> onSeveral,
  final FieldFormula? formula,
  final NewId? ids,
  final bool kinds = false,
}) extends StatefulWidget {
  @override
  State<FieldMenu> createState() => _FieldMenuState();
}

class _FieldMenuState() extends State<FieldMenu> with Owns {
  late final _focus = own(
    FocusNode(debugLabel: 'Field menu', onKeyEvent: _key),
  );
  late final _option = own(TextEditingController());
  late final _add = own(
    FocusNode(
      onKeyEvent: (_, event) {
        if (!_option.value.composing.isCollapsed) return .skipRemainingHandlers;
        if (event.logicalKey == .arrowDown || event.logicalKey == .arrowUp) {
          _focus.requestFocus();
          return _keys(event);
        }
        if (event.logicalKey != .enter && event.logicalKey != .numpadEnter) {
          return .ignored;
        }
        if (event is KeyDownEvent) _addOption(_option.text);
        return .handled;
      },
    ),
  );
  void _addOption(String text) {
    final trimmed = text.trim();
    if (trimmed.isEmpty) return;
    widget.onAddOption(trimmed).then((added) {
      if (mounted && added && _option.text == text) _option.clear();
    });
  }

  late KeyEventResult Function(KeyEvent) _keys;
  var _at = 0;
  late _Open? _open = widget.kinds ? .kind : null;
  var _numbering = false;
  String? _editing;

  @override
  void initState() {
    super.initState();
    listen(widget.name, _typed);
    afterBuild(_focus.requestFocus);
  }

  void _typed() {
    if (_at != 0) setState(() => _at = 0);
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) =>
      switch (event.logicalKey) {
        .home || .end when _at == 0 => .ignored,
        _ => _keys(event),
      };

  void _toggle(_Open section) {
    _focus.requestFocus();
    setState(() => _open = _open == section ? null : section);
  }

  void _edit(BridgeOption option) {
    if (_editing == option.id) _focus.requestFocus();
    setState(() => _editing = _editing == option.id ? null : option.id);
  }

  MenuRow _optionRow(BuildContext context, BridgeOption option) {
    final ws = context.ws;
    final field = widget.field.id;
    return .custom(
      label: option.name,
      key: Key('option ${option.id}'),
      checked: _editing == option.id,
      leading: Container(
        width: WsMetrics.iconMd,
        height: WsMetrics.iconMd,
        decoration: roundedBox(_tones(ws)[option.color % 10]),
      ),
      onTap: () => _edit(option),
      child: reviewedOption(
        context,
        widget.table,
        field,
        option.id,
        Text(option.name, overflow: .ellipsis),
      ),
    );
  }

  static List<Color> _tones(WsPalette ws) => [
    ws.tag0,
    ws.tag1,
    ws.tag2,
    ws.tag3,
    ws.tag4,
    ws.tag5,
    ws.tag6,
    ws.tag7,
    ws.tag8,
    ws.tag9,
  ];

  List<MenuEntry> _formatRows(BuildContext context) {
    final format =
        widget.field.format ??
        const BridgeNumberFormat(
          style: .plain,
          currency: '',
          decimals: null,
          thousands: true,
        );
    final style = format.style;
    BridgeNumberFormat with_({
      BridgeNumberStyle? style,
      String? currency,
      int? decimals,
      bool clearDecimals = false,
      bool? thousands,
    }) => BridgeNumberFormat(
      style: style ?? format.style,
      currency: currency ?? format.currency,
      decimals: clearDecimals ? null : decimals ?? format.decimals,
      thousands: thousands ?? format.thousands,
    );
    String styleLabel() => switch (style) {
      .plain => 'Number',
      .percent => 'Percent',
      .currency => format.currency,
    };
    final decimals = format.decimals;
    return [
      MenuRow(
        key: const Key('field format'),
        icon: LucideIcons.hash,
        label: 'Format',
        detail: styleLabel(),
        checked: _open == .format,
        onTap: () => _toggle(.format),
      ),
      if (_open == .format) ...[
        MenuRow(
          key: const Key('format number'),
          label: 'Number',
          checked: style == .plain,
          onTap: () => widget.onFormat(with_(style: .plain)),
        ),
        MenuRow(
          key: const Key('format percent'),
          label: 'Percent',
          checked: style == .percent,
          onTap: () => widget.onFormat(with_(style: .percent)),
        ),
        for (final code in _currencies)
          MenuRow(
            key: Key('format $code'),
            label: code,
            checked: style == .currency && format.currency == code,
            onTap: () =>
                widget.onFormat(with_(style: .currency, currency: code)),
          ),
        MenuRow(
          key: const Key('format decimals'),
          label: 'Decimals',
          detail: decimals == null ? 'Auto' : '$decimals',
          onTap: () => widget.onFormat(switch (decimals) {
            null => with_(decimals: 0),
            >= 8 => with_(clearDecimals: true),
            final decimals => with_(decimals: decimals + 1),
          }),
        ),
        MenuRow(
          key: const Key('format thousands'),
          label: 'Thousands separator',
          checked: format.thousands,
          onTap: () => widget.onFormat(with_(thousands: !format.thousands)),
        ),
      ],
    ];
  }

  Widget _optionEditor(BuildContext context, BridgeOption option) {
    final ws = context.ws;
    Future<bool> save(String name, int color) {
      final trimmed = name.trim();
      return widget.onOption(
        option,
        trimmed.isEmpty ? option.name : trimmed,
        color,
      );
    }

    return BlurEdit(
      key: ValueKey(option.id),
      autofocus: true,
      finishing: widget.formula?.state.finishing,
      value: option.name,
      save: (text) => save(text, option.color),
      builder: (name, focus) => TextFieldTapRegion(
        child: Padding(
          padding: const .all(WsMetrics.space1),
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: [
              menuField(
                ws,
                child: Semantics(
                  label: 'Name',
                  child: Focus(
                    canRequestFocus: false,
                    onKeyEvent: (_, event) {
                      if (event.logicalKey != .escape) return .ignored;
                      if (!name.value.composing.isCollapsed) {
                        return .skipRemainingHandlers;
                      }
                      if (event is KeyDownEvent) {
                        name.text = option.name;
                        widget.onClose(drop: true);
                      }
                      return .handled;
                    },
                    child: NameText(
                      field: const Key('option name'),
                      controller: name,
                      focusNode: focus,
                      onSubmitted: (_) => _focus.requestFocus(),
                      selectAllOnFocus: false,
                      style: uiStyle(ws.text),
                      decoration: const .collapsed(hintText: null),
                    ),
                  ),
                ),
              ),
              Padding(
                padding: const .symmetric(vertical: WsMetrics.space1),
                child: Wrap(
                  spacing: WsMetrics.space2,
                  runSpacing: WsMetrics.space2,
                  children: [
                    for (final (at, tone) in _tones(ws).indexed)
                      TapButton(
                        key: Key('option color $at'),
                        label: 'Color ${at + 1}',
                        selected: at == option.color,
                        onTap: () => unawaited(save(name.text, at)),
                        child: Container(
                          width: WsMetrics.iconMd,
                          height: WsMetrics.iconMd,
                          decoration: BoxDecoration(
                            color: tone,
                            shape: .circle,
                            border: at == option.color
                                ? .all(color: ws.text, width: 2)
                                : null,
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final kind = widget.field.kind;
    final shown = widget.field.shown;
    final id = draftAt(widget.table, field: widget.field.id, view: 'formula');
    final ids = widget.ids;
    if (ids != null && _numbering) {
      return IdForm(
        id: ids,
        name: _numbered.hasMatch(widget.name.text) ? '' : widget.name.text,
        onKind: () {
          setState(() => _numbering = false);
          afterBuild(_focus.requestFocus);
        },
        onClose: widget.onClose,
      );
    }
    final choices = [
      ...widget.field.found ? ShownKind.addable : ShownKind.convertible,
      if (widget.field.found) ...[
        if (ids != null) ShownKind.id,
        ShownKind.createdTime,
        ShownKind.createdBy,
        ShownKind.editedTime,
        ShownKind.editedBy,
      ],
    ];
    final entries = <MenuEntry>[
      menuNameField(ws, widget.name, _focus),
      MenuRow(
        key: const Key('field kind'),
        icon: shown.icon,
        label: shown.label,
        detail: 'kind',
        onTap: choices.contains(shown) ? () => _toggle(.kind) : null,
      ),
      if (_open == .kind)
        for (final choice in choices) ...[
          if (choice == (ids == null ? ShownKind.createdTime : ShownKind.id))
            const MenuHeading('Filled in by Liquid'),
          MenuRow(
            key: Key('kind ${choice.name}'),
            icon: choice.icon,
            label: choice.label,
            checked: choice == shown,
            onTap: () {
              if (choice == .id) return setState(() => _numbering = true);
              setState(() => _open = null);
              widget.onKind(choice);
            },
          ),
        ],
      if (widget.formula case final formula? when kind == .formula)
        MenuWidget(
          Padding(
            padding: const .all(WsMetrics.space1),
            child: FormulaField(
              finishing: formula.state.finishing,
              key: ValueKey(id),
              target: formula.state.pendingValues.editing(id, widget.field),
              saveOnDispose: true,
              formula: widget.field.formula,
              names: formula.names,
              known: formula.known,
              linked: (token) =>
                  formula.linked(token.substring(1, token.length - 1)),
              onCommit: formula.write,
              onDone: () {},
              always: true,
            ),
          ),
        ),
      if (kind == .id)
        MenuWidget(
          Padding(
            padding: const .all(WsMetrics.space1),
            child: PrefixEditor(
              key: ValueKey(widget.field.prefix),
              prefix: widget.field.prefix,
              onWrite: widget.onPrefix,
              onClose: widget.onClose,
            ),
          ),
        ),
      if (kind == .number) ..._formatRows(context),
      if (kind == .select || kind == .link)
        MenuWidget(
          HoldsChoice(field: widget.field, onSeveral: widget.onSeveral),
        ),
      if (kind == .select) ...[
        MenuRow(
          key: const Key('field options'),
          icon: LucideIcons.list,
          label: 'Options',
          detail: '${widget.field.options.length}',
          checked: _open == .options,
          onTap: () {
            _toggle(.options);
            if (_open == .options) afterBuild(_add.requestFocus);
          },
        ),
        if (_open == .options)
          MenuWidget(
            menuField(
              ws,
              child: NameText(
                controller: _option,
                focusNode: _add,
                decoration: const .collapsed(hintText: 'Add option'),
                onSubmitted: _addOption,
              ),
            ),
          ),
        if (_open == .options)
          for (final option in widget.field.options) ...[
            _optionRow(context, option),
            if (_editing == option.id) ...[
              MenuWidget(_optionEditor(context, option)),
              MenuRow(
                key: Key('option remove ${option.id}'),
                icon: LucideIcons.trash,
                label: 'Remove option…',
                danger: true,
                onTap: () {
                  _focus.requestFocus();
                  widget.onRemoveOption(option);
                },
              ),
            ],
          ],
      ],
      const MenuDivider(),
      MenuRow(
        icon: LucideIcons.columns3,
        label: 'Select column',
        onTap: widget.onSelect,
      ),
      MenuRow(
        icon: LucideIcons.trash,
        label: 'Delete field…',
        danger: true,
        onTap: () => widget.onDelete(),
      ),
    ];
    final rows = [
      0,
      for (final (i, entry) in entries.indexed)
        if (entry is MenuRow && entry.onTap != null) i,
    ];
    if (!rows.contains(_at)) _at = 0;
    void highlight(int at) => setState(() => _at = at);
    final picker = Picker(
      field: widget.name,
      count: rows.length,
      chosen: rows.indexOf(_at),
      onChoose: (i) => highlight(rows[i]),
      onEscape: () => widget.onClose(drop: true),
      onTake: (i) =>
          i == 0 ? widget.onClose() : (entries[rows[i]] as MenuRow).onTap!(),
    );
    _keys = (event) => picker.key(event, current: rows.indexOf(_at));
    return Menu(
      key: const Key('field menu'),
      width: 230,
      highlight: _at,
      onHighlight: highlight,
      entries: entries,
    );
  }
}

Future<bool> confirmRemoveOption(
  BuildContext context,
  BridgeOption option, {
  required bool changed,
}) => confirmDanger(
  context,
  title: 'Remove the option “${option.name}”?',
  action: changed ? 'Remove anyway' : 'Remove option',
  text: changed
      ? 'Values or settings in this field changed since you confirmed. Removing the option also clears new uses of it and turns off Automations that use it.'
      : 'Its values go empty in all rows, and Automations that use it turn off.',
);

Future<bool> confirmDeleteField(
  BuildContext context,
  BridgeField field,
  int? rows,
) => confirmDanger(
  context,
  title: 'Delete the field “${field.name}”?',
  action: rows == null ? 'Delete anyway' : 'Delete field',
  text: switch (rows) {
    null when field.kind == .id => 'Values or settings in this field changed since you confirmed. Every row keeps its number.',
    null => 'Values or settings in this field changed since you confirmed. Deleting it removes all values, including new ones.',
    _ when field.kind == .id =>
      'Every row keeps its number. Add an ID field again to show them.',
    0 => 'It holds no values yet.',
    1 => 'Its value in 1 row goes with it.',
    _ => 'Its values in all $rows rows go with it.',
  },
);

class const FieldFormula({
  required final WorkspaceState state,
  required final List<String?> names,
  required final List<Suggestion> Function() known,
  required final List<Suggestion> Function(String field) linked,
  required final Future<void> Function(String formula, int version) write,
});

class FieldMenus({
  required final WorkspaceState state,
  required final void Function(String field) select,
  required final NewId? Function(BridgeField field) ids,
  required final BridgeField? Function(String? id) fieldOf,
  required final List<BridgeField> Function() fields,
  required final (String, String) Function() table,
  required final Future<void> Function(
    String field,
    String formula,
    int version,
  )
  formula,
  required final List<Suggestion> Function(String field) linked,
  required final void Function(String field, String name) rename,
  required final Future<bool> Function(
    String field,
    String? option,
    String name,
    int color,
  )
  option,
  required final void Function(String field, ShownKind kind) kind,
  required final void Function(String field, BridgeNumberFormat format) format,
  required final Future<void> Function(String field, String prefix) prefix,
  required final void Function(BridgeField field, bool several) several,
  required final Future<bool> Function(
    BridgeField field, [
    BridgeOption? option,
  ])
  remove,
  final Widget Function(BridgeField field)? custom,
}) extends ChangeNotifier {
  String? open;
  FocusNode? _before;

  final _buttons = <String, FocusNode>{};
  FocusNode button(String field) => _buttons.putIfAbsent(field, FocusNode.new);

  final name = TextEditingController();
  String _opened = '';

  (String, String)? _asking;

  var _disposed = false;

  var _kinds = false;

  void toggle(BridgeField field, {bool kinds = false}) {
    final wasOpen = open == field.id;
    close();
    if (wasOpen) return;
    name.value = TextEditingValue(
      text: field.name,
      selection: .collapsed(offset: field.name.length),
    );
    _opened = field.name;
    _kinds = kinds;
    _before = FocusManager.instance.primaryFocus;
    open = field.id;
    notifyListeners();
  }

  void back({bool drop = false}) {
    close(drop: drop);
    final before = _before;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (before?.context != null && before is! FocusScopeNode) {
        before!.requestFocus();
      }
    });
  }

  void close({bool drop = false}) {
    if (open == null) return;
    if (!drop) renameTyped();
    open = null;
    notifyListeners();
  }

  void renameTyped() {
    if (_asking case (final field, final typed)) {
      _asking = null;
      rename(field, typed);
    }
    final field = open;
    final typed = name.text.trim();
    if (field == null || typed.isEmpty || typed == _opened) return;
    _opened = typed;
    rename(field, typed);
  }

  void selectOpen(BridgeField field) {
    close();
    select(field.id);
  }

  Future<void> delete() async {
    final field = fieldOf(open);
    final typed = name.text.trim();
    if (field != null && typed.isNotEmpty && typed != _opened) {
      _asking = (field.id, typed);
    }
    close(drop: true);
    if (field == null) return;
    final confirmed = await remove(field);
    final asked = _asking;
    _asking = null;
    if (!confirmed) {
      if (asked case (final id, final kept) when !_disposed) rename(id, kept);
    }
  }

  void read() {
    if (open != null && fieldOf(open) == null) close(drop: true);
  }

  Widget view(BuildContext context) {
    final field = fieldOf(open);
    if (field == null) return const SizedBox.shrink();
    if (custom case final custom?) return custom(field);
    return FieldMenu(
      table: table().$1,
      field: field,
      name: name,
      onClose: back,
      ids: field.found ? ids(field) : null,
      kinds: _kinds,
      onDelete: () => unawaited(delete()),
      onSelect: () => selectOpen(field),
      onAddOption: (name) => option(field.id, null, name, nextColor(field)),
      onOption: (option, name, color) =>
          this.option(field.id, option.id, name, color),
      onRemoveOption: (option) => unawaited(remove(field, option)),
      onKind: (kind) => this.kind(field.id, kind),
      onFormat: (format) => this.format(field.id, format),
      onPrefix: (prefix) => this.prefix(field.id, prefix),
      onSeveral: (several) => this.several(field, several),
      formula: FieldFormula(
        state: state,
        names: tokenNames(field.formula, (ids, link) {
          final (id, name) = table();
          if (link case [final source]) {
            return linked(source)
                .where((known) => known.reference?.token == '{${ids.single}}')
                .firstOrNull
                ?.name;
          }
          return switch (ids) {
            [final field] => fieldOf(field)?.name,
            [final other, final field] when other == id => switch (fieldOf(
              field,
            )) {
              final known? => '$name.${known.name}',
              null => null,
            },
            _ => 'Reference',
          };
        }),
        linked: linked,
        known: () => [...fieldNames(fields(), field.id), ...formulaFunctions],
        write: (formula, version) => this.formula(field.id, formula, version),
      ),
    );
  }

  @override
  void dispose() {
    _disposed = true;
    for (final node in _buttons.values) {
      node.dispose();
    }
    name.dispose();
    super.dispose();
  }
}
