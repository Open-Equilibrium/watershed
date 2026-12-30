import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_review.dart';
import 'confirm_danger.dart';
import 'field_panel.dart';
import 'formula_field.dart';
import 'formula_text.dart';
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
  required final void Function(BridgeOption option, String name, int color)
  onOption,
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

class _FieldMenuState() extends State<FieldMenu> {
  late final _focus = FocusNode(debugLabel: 'Field menu', onKeyEvent: _key);

  var _deleting = false;
  late _Open? _open = widget.kinds ? .kind : null;
  var _numbering = false;
  String? _editing;
  final _optionName = TextEditingController();

  @override
  void initState() {
    super.initState();
    widget.name.addListener(_typed);
    afterBuild(_focus.requestFocus);
  }

  void _typed() {
    if (_deleting) setState(() => _deleting = false);
  }

  @override
  void dispose() {
    widget.name.removeListener(_typed);
    _optionName.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _toggle(_Open section) =>
      setState(() => _open = _open == section ? null : section);

  void _edit(BridgeOption option) => setState(() {
    final editing = _editing == option.id ? null : option.id;
    _editing = editing;
    writeText(_optionName, TextEditingValue(text: option.name));
  });

  MenuRow _optionRow(BuildContext context, BridgeOption option) {
    final ws = context.ws;
    final field = widget.field.id;
    return MenuRow.custom(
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
    return Padding(
      padding: const .all(WsMetrics.space1),
      child: Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        children: [
          Container(
            height: WsMetrics.rowMenu,
            padding: const .symmetric(horizontal: WsMetrics.space3),
            alignment: .centerLeft,
            decoration: roundedBox(
              ws.card,
              border: ws.focus,
              width: WsMetrics.focusWidth,
            ),
            child: Semantics(
              label: 'Name',
              child: TextField(
                key: const Key('option name'),
                controller: _optionName,
                selectAllOnFocus: false,
                style: uiStyle(ws.text),
                decoration: const .collapsed(hintText: null),
                onSubmitted: (name) => widget.onOption(
                  option,
                  name.trim().isEmpty ? option.name : name.trim(),
                  option.color,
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
                    onTap: () => widget.onOption(
                      option,
                      _optionName.text.trim().isEmpty
                          ? option.name
                          : _optionName.text.trim(),
                      at,
                    ),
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
    );
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent || !widget.name.value.composing.isCollapsed) {
      return .ignored;
    }
    switch (event.logicalKey) {
      case .arrowDown || .arrowUp:
        setState(() => _deleting = !_deleting);
      case .enter || .numpadEnter:
        if (event is KeyRepeatEvent) break;
        _deleting ? widget.onDelete() : widget.onClose();
      case .escape:
        widget.onClose(drop: true);
      default:
        return .ignored;
    }
    return .handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final kind = widget.field.kind;
    final shown = widget.field.shown;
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
      if (widget.field.found && ids != null) ShownKind.id,
    ];
    final entries = <MenuEntry>[
      MenuWidget(
        Container(
          height: WsMetrics.rowMenu,
          margin: const .all(WsMetrics.space1),
          padding: const .symmetric(horizontal: WsMetrics.space3),
          alignment: .centerLeft,
          decoration: roundedBox(
            ws.card,
            border: ws.focus,
            width: WsMetrics.focusWidth,
          ),
          child: Semantics(
            label: 'Name',
            child: TextField(
              controller: widget.name,
              focusNode: _focus,
              selectAllOnFocus: false,
              style: uiStyle(ws.text),
              decoration: const .collapsed(hintText: null),
            ),
          ),
        ),
      ),
      MenuWidget(
        TapButton(
          key: const Key('field kind'),
          expanded: _open == .kind,
          onTap: choices.contains(shown) ? () => _toggle(.kind) : null,
          child: _kindRow(context, shown),
        ),
      ),
      if (_open == .kind)
        for (final choice in choices)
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
      if (widget.formula case final formula? when kind == .formula)
        MenuWidget(
          Padding(
            padding: const .all(WsMetrics.space1),
            child: FormulaField(
              key: ValueKey(widget.field.formula),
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
          onTap: () =>
              setState(() => _open = _open == .options ? null : .options),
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
                onTap: () => widget.onRemoveOption(option),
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
    return Menu(
      key: const Key('field menu'),
      width: 230,
      highlight: _deleting ? entries.length - 1 : 0,
      onHighlight: (_) => setState(() => _deleting = true),
      entries: entries,
    );
  }

  static Widget _kindRow(BuildContext context, ShownKind kind) {
    final ws = context.ws;
    return Container(
      height: WsMetrics.rowMenu,
      padding: const .symmetric(horizontal: WsMetrics.space3),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          Icon(kind.icon, size: WsMetrics.iconMd, color: ws.textMuted),
          Expanded(child: Text(kind.label, style: uiStyle(ws.text))),
          Text('kind', style: smallStyle(ws.textFaint)),
        ],
      ),
    );
  }
}

Future<bool> confirmRemoveOption(
  BuildContext context,
  BridgeOption option,
) => confirmDanger(
  context,
  title: 'Remove the option “${option.name}”?',
  action: 'Remove option',
  text:
      'Its values go empty in all rows, and Automations that use it turn off.',
);

Future<bool> confirmDeleteField(
  BuildContext context,
  BridgeField field,
  int? rows,
) => confirmDanger(
  context,
  title: 'Delete the field “${field.name}”?',
  action: 'Delete field',
  text: switch (rows) {
    _ when field.kind == .id =>
      'Every row keeps its number. Add an ID field again to show them.',
    null => 'Its values in all rows go with it.',
    0 => 'It holds no values yet.',
    1 => 'Its value in 1 row goes with it.',
    _ => 'Its values in all $rows rows go with it.',
  },
);

class const FieldFormula({
  required final List<String?> names,
  required final List<Suggestion> Function() known,
  required final List<Suggestion> Function(String field) linked,
  required final Future<void> Function(String formula) write,
});

class FieldMenus({
  required final void Function(String field) select,
  required final NewId? Function(BridgeField field) ids,
  required final BridgeField? Function(String? id) fieldOf,
  required final List<BridgeField> Function() fields,
  required final (String, String) Function() table,
  required final Future<void> Function(String field, String formula) formula,
  required final List<Suggestion> Function(String field) linked,
  required final void Function(String field, String name) rename,
  required final void Function(
    String field,
    String option,
    String name,
    int color,
  )
  option,
  required final Future<void> Function(String field, BridgeOption option)
  removeOption,
  required final void Function(String field, ShownKind kind) kind,
  required final void Function(String field, BridgeNumberFormat format) format,
  required final Future<void> Function(String field, String prefix) prefix,
  required final void Function(BridgeField field, bool several) several,
  required final Future<void> Function(String field) remove,
  required final Future<bool> Function(BridgeField field) confirm,
  final Widget Function(BridgeField field)? custom,
}) extends ChangeNotifier {
  String? open;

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
    open = field.id;
    notifyListeners();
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
    final confirmed = await confirm(field);
    final asked = _asking;
    _asking = null;
    if (!confirmed) {
      if (asked case (final id, final kept) when !_disposed) rename(id, kept);
      return;
    }
    if (!_disposed) await remove(field.id);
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
      onClose: close,
      ids: field.found ? ids(field) : null,
      kinds: _kinds,
      onDelete: () => unawaited(delete()),
      onSelect: () => selectOpen(field),
      onOption: (option, name, color) =>
          this.option(field.id, option.id, name, color),
      onRemoveOption: (option) => unawaited(removeOption(field.id, option)),
      onKind: (kind) => this.kind(field.id, kind),
      onFormat: (format) => this.format(field.id, format),
      onPrefix: (prefix) => this.prefix(field.id, prefix),
      onSeveral: (several) => this.several(field, several),
      formula: FieldFormula(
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
        known: () => [
          for (final other in fields())
            if (other.id != field.id)
              Suggestion(
                other.name,
                'Field',
                reference: Reference('{${other.id}}', other.name),
              ),
          for (final name in formulaFunctions) Suggestion(name, 'Function'),
        ],
        write: (formula) => this.formula(field.id, formula),
      ),
    );
  }

  @override
  void dispose() {
    _disposed = true;
    name.dispose();
    super.dispose();
  }
}
