import 'dart:async';

import 'focus_gate.dart';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'field_panel.dart';
import 'formula_field.dart';
import 'formula_text.dart';

enum _Open { kind, format, options }

const _typeChoices = [
  BridgeFieldKind.text,
  BridgeFieldKind.number,
  BridgeFieldKind.select,
  BridgeFieldKind.date,
  BridgeFieldKind.checkbox,
];

const _currencies = ['USD', 'EUR', 'GBP'];

class FieldMenu extends StatefulWidget {
  const FieldMenu({
    super.key,
    this.request,
    required this.field,
    required this.name,
    required this.onClose,
    required this.onDelete,
    required this.onOption,
    required this.onRemoveOption,
    required this.onKind,
    required this.onFormat,
    this.formula,
  });

  final BridgeField field;

  final FieldFormula? formula;

  final TextEditingController name;

  final void Function({bool drop}) onClose;
  final VoidCallback onDelete;
  final void Function(BridgeOption option, String name, int color) onOption;
  final void Function(BridgeOption option) onRemoveOption;
  final ValueChanged<BridgeFieldKind> onKind;
  final ValueChanged<BridgeNumberFormat> onFormat;

  final Object? request;

  @override
  State<FieldMenu> createState() => _FieldMenuState();
}

class _FieldMenuState extends State<FieldMenu> {
  late final _focus = FocusNode(debugLabel: 'Field menu', onKeyEvent: _key);

  var _deleting = false;
  _Open? _open;
  String? _editing;
  final _optionName = TextEditingController();

  @override
  void initState() {
    super.initState();
    widget.name.addListener(_typed);
    final request = widget.request;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) focusAfterWait(request, _focus);
    });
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
    return MenuRow(
      key: Key('option ${option.id}'),
      label: option.name,
      checked: _editing == option.id,
      leading: Container(
        width: WsMetrics.iconMd,
        height: WsMetrics.iconMd,
        decoration: BoxDecoration(
          color: _tones(ws)[option.color % 10],
          borderRadius: BorderRadius.circular(WsMetrics.radiusSm),
        ),
      ),
      onTap: () => _edit(option),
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
          style: BridgeNumberStyle.plain,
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
      BridgeNumberStyle.plain => 'Number',
      BridgeNumberStyle.percent => 'Percent',
      BridgeNumberStyle.currency => format.currency,
    };
    final decimals = format.decimals;
    return [
      MenuRow(
        key: const Key('field format'),
        icon: LucideIcons.hash,
        label: 'Format',
        detail: styleLabel(),
        checked: _open == _Open.format,
        onTap: () => _toggle(_Open.format),
      ),
      if (_open == _Open.format) ...[
        MenuRow(
          key: const Key('format number'),
          label: 'Number',
          checked: style == BridgeNumberStyle.plain,
          onTap: () => widget.onFormat(with_(style: BridgeNumberStyle.plain)),
        ),
        MenuRow(
          key: const Key('format percent'),
          label: 'Percent',
          checked: style == BridgeNumberStyle.percent,
          onTap: () => widget.onFormat(with_(style: BridgeNumberStyle.percent)),
        ),
        for (final code in _currencies)
          MenuRow(
            key: Key('format $code'),
            label: code,
            checked:
                style == BridgeNumberStyle.currency && format.currency == code,
            onTap: () => widget.onFormat(
              with_(style: BridgeNumberStyle.currency, currency: code),
            ),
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
      padding: const EdgeInsets.all(WsMetrics.space1),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Container(
            height: WsMetrics.rowMenu,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
            alignment: Alignment.centerLeft,
            decoration: BoxDecoration(
              color: ws.canvas,
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
              border: Border.all(color: ws.focus, width: WsMetrics.focusWidth),
            ),
            child: TextField(
              key: const Key('option name'),
              controller: _optionName,
              selectAllOnFocus: false,
              style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
              decoration: const InputDecoration.collapsed(hintText: null),
              onSubmitted: (name) => widget.onOption(
                option,
                name.trim().isEmpty ? option.name : name.trim(),
                option.color,
              ),
            ),
          ),
          Padding(
            padding: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
            child: Wrap(
              spacing: WsMetrics.space2,
              runSpacing: WsMetrics.space2,
              children: [
                for (final (at, tone) in _tones(ws).indexed)
                  GestureDetector(
                    key: Key('option color $at'),
                    behavior: HitTestBehavior.opaque,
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
                        shape: BoxShape.circle,
                        border: at == option.color
                            ? Border.all(color: ws.text, width: 2)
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
      return KeyEventResult.ignored;
    }
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown || LogicalKeyboardKey.arrowUp:
        setState(() => _deleting = !_deleting);
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        if (event is KeyRepeatEvent) break;
        _deleting ? widget.onDelete() : widget.onClose();
      case LogicalKeyboardKey.escape:
        widget.onClose(drop: true);
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final kind = widget.field.kind;
    final entries = <MenuEntry>[
      MenuWidget(
        Container(
          height: WsMetrics.rowMenu,
          margin: const EdgeInsets.all(WsMetrics.space1),
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
          alignment: Alignment.centerLeft,
          decoration: BoxDecoration(
            color: ws.canvas,
            borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
            border: Border.all(color: ws.focus, width: WsMetrics.focusWidth),
          ),
          child: TextField(
            controller: widget.name,
            focusNode: _focus,
            selectAllOnFocus: false,
            style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
            decoration: const InputDecoration.collapsed(hintText: null),
          ),
        ),
      ),
      MenuWidget(
        GestureDetector(
          key: const Key('field kind'),
          behavior: HitTestBehavior.opaque,
          onTap: _typeChoices.contains(kind) ? () => _toggle(_Open.kind) : null,
          child: _kindRow(context, kind),
        ),
      ),
      if (_open == _Open.kind)
        for (final choice in _typeChoices)
          MenuRow(
            key: Key('kind ${choice.name}'),
            icon: fieldKindIcon(choice),
            label: fieldKindName(choice),
            checked: choice == kind,
            onTap: () {
              setState(() => _open = null);
              widget.onKind(choice);
            },
          ),
      if (widget.formula case final formula?
          when kind == BridgeFieldKind.formula)
        MenuWidget(
          Padding(
            padding: const EdgeInsets.all(WsMetrics.space1),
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
      if (kind == BridgeFieldKind.number) ..._formatRows(context),
      if (kind == BridgeFieldKind.select) ...[
        MenuRow(
          key: const Key('field options'),
          icon: LucideIcons.list,
          label: 'Options',
          detail: '${widget.field.options.length}',
          checked: _open == _Open.options,
          onTap: () => setState(
            () => _open = _open == _Open.options ? null : _Open.options,
          ),
        ),
        if (_open == _Open.options)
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

  static Widget _kindRow(BuildContext context, BridgeFieldKind kind) {
    final ws = context.ws;
    return Container(
      height: WsMetrics.rowMenu,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          Icon(
            fieldKindIcon(kind),
            size: WsMetrics.iconMd,
            color: ws.textMuted,
          ),
          Expanded(
            child: Text(
              fieldKindName(kind),
              style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
            ),
          ),
          Text(
            'kind',
            style: TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textFaint),
          ),
        ],
      ),
    );
  }
}

Future<bool> confirmRemoveOption(
  BuildContext context,
  BridgeOption option,
) async =>
    await showDialog<bool>(
      context: context,
      builder: (context) => DangerDialog(
        title: 'Remove the option “${option.name}”?',
        action: 'Remove option',
        children: [
          Text(
            'Its values go empty in all rows, and Automations that use it turn off.',
            style: DangerDialog.text(context),
          ),
        ],
      ),
    ) ??
    false;

Future<bool> confirmDeleteField(
  BuildContext context,
  BridgeField field,
  int? rows,
) async =>
    await showDialog<bool>(
      context: context,
      builder: (context) => DangerDialog(
        title: 'Delete the field “${field.name}”?',
        action: 'Delete field',
        children: [
          Text(switch (rows) {
            null => 'Its values in all rows go with it.',
            0 => 'It holds no values yet.',
            1 => 'Its value in 1 row goes with it.',
            _ => 'Its values in all $rows rows go with it.',
          }, style: DangerDialog.text(context)),
        ],
      ),
    ) ??
    false;

class FieldFormula {
  const FieldFormula({
    required this.names,
    required this.known,
    required this.linked,
    required this.write,
  });

  final List<String?> names;
  final List<Suggestion> Function() known;
  final List<Suggestion> Function(String field) linked;
  final Future<void> Function(String formula) write;
}

class FieldMenus extends ChangeNotifier {
  FieldMenus({
    required this.fieldOf,
    required this.beginRequest,
    required this.fields,
    required this.table,
    required this.formula,
    required this.linked,
    required this.rename,
    required this.option,
    required this.removeOption,
    required this.kind,
    required this.format,
    required this.remove,
    required this.confirm,
  });

  final BridgeField? Function(String? id) fieldOf;
  final Object Function() beginRequest;
  Object? _request;

  final List<BridgeField> Function() fields;

  final (String, String) Function() table;

  final Future<void> Function(String field, String formula) formula;

  final List<Suggestion> Function(String field) linked;

  final void Function(String field, String name) rename;

  final void Function(String field, String option, String name, int color)
  option;

  final Future<void> Function(String field, BridgeOption option) removeOption;

  final void Function(String field, BridgeFieldKind kind) kind;

  final void Function(String field, BridgeNumberFormat format) format;

  final Future<void> Function(String field) remove;

  final Future<bool> Function(BridgeField field) confirm;

  String? open;

  final name = TextEditingController();
  String _opened = '';

  (String, String)? _asking;

  var _disposed = false;

  void toggle(BridgeField field) {
    final wasOpen = open == field.id;
    close();
    if (wasOpen) return;
    _request = beginRequest();
    name.value = TextEditingValue(
      text: field.name,
      selection: TextSelection.collapsed(offset: field.name.length),
    );
    _opened = field.name;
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
    return FieldMenu(
      request: _request,
      field: field,
      name: name,
      onClose: close,
      onDelete: () => unawaited(delete()),
      onOption: (option, name, color) =>
          this.option(field.id, option.id, name, color),
      onRemoveOption: (option) => unawaited(removeOption(field.id, option)),
      onKind: (kind) => this.kind(field.id, kind),
      onFormat: (format) => this.format(field.id, format),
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
