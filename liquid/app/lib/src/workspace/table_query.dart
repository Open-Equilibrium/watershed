import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../after_build.dart';
import '../controls.dart';
import '../text.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'cell_values.dart';
import 'field_panel.dart';
import 'lookup.dart';
import 'same_content.dart';
import 'table_cells.dart';

const _menuWidth = 280.0;
const _menuHeight = 360.0;

class const QueryChip({
  super.key,
  final IconData? icon,
  required final String label,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return TapButton(
      onTap: onTap,
      child: Container(
        height: 24,
        padding: const .symmetric(horizontal: WsMetrics.space3),
        decoration: BoxDecoration(
          color: ws.accentSubtle,
          borderRadius: .circular(WsMetrics.radiusRound),
        ),
        child: Row(
          mainAxisSize: .min,
          children: [
            if (icon case final icon?) ...[
              Icon(icon, size: 12, color: ws.accent),
              const SizedBox(width: WsMetrics.space2),
            ],
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 240),
              child: OneLine(label, smallStyle(ws.accent)),
            ),
          ],
        ),
      ),
    );
  }
}

String sortDirection(BridgeField field, BridgeSort sort) =>
    switch (field.kind.valueKind) {
      .id when field.prefix.isNotEmpty =>
        sort.descending ? 'Newest first' : 'Oldest first',
      _ => sort.descending ? 'Descending' : 'Ascending',
    };

String? filterLabel(
  BridgeFilter filter,
  List<BridgeField> fields,
  NumberFormat numbers,
  DateFormat days,
) {
  final field = fields.byId(filter.field);
  if (field == null) return null;
  final value = filter.value;
  final name = field.name;
  final named = {
    for (final id in heldValues(value))
      heldName(field, value, id) ?? 'a removed option',
  }.join(', ');
  String shown(String? stored) => switch (DateTime.tryParse(stored ?? '')) {
    final day? => days.format(day),
    null => stored ?? '',
  };
  return switch (matchOf(field, filter.matches)) {
    .anyOf => '$name contains any of $named',
    .allOf => '$name contains all of $named',
    .noneOf => '$name contains none of $named',
    .empty => '$name is empty',
    .notEmpty => '$name is not empty',
    .contains => '$name contains ${value?.text ?? ''}',
    .thisRow => '$name is this row',
    .between =>
      '$name is between ${shown(value?.text)} and ${shown(filter.until)}',
    .moving => '$name: ${movingDateName(filter.moving!).toLowerCase()}',
    .above when field.kind.valueKind == .date =>
      '$name is after ${shown(value?.text)}',
    .below when field.kind.valueKind == .date =>
      '$name is before ${shown(value?.text)}',
    .isNot when value?.kind == .select =>
      '$name is not ${field.options.byId(value!.text)?.name ?? 'a removed option'}',
    .isNot || .above || .below => null,
    .is_ => switch (value?.kind) {
      .number when field.kind == .id =>
        '$name is ${field.prefix}-${value!.number.toInt()}',
      .number => '$name is ${numberText(numbers, value!.number)}',
      .checkbox => value!.checked ? '$name is ticked' : '$name is not ticked',
      .date => '$name is ${shown(value!.text)}',
      .select =>
        '$name is ${field.options.byId(value!.text)?.name ?? 'a removed option'}',
      .links => '$name is $named',
      _ => '$name is ${value?.text ?? ''}',
    },
  };
}

class const _Panel({
  required final VoidCallback onEscape,
  required final Widget child,
  final bool takesKeys = true,
}) extends StatefulWidget {
  @override
  State<_Panel> createState() => _PanelState();
}

class _PanelState() extends State<_Panel> {
  final _focus = FocusNode(debugLabel: 'Table query menu');

  @override
  void initState() {
    super.initState();
    _takeKeys();
  }

  @override
  void didUpdateWidget(_Panel old) {
    super.didUpdateWidget(old);
    if (!old.takesKeys) _takeKeys();
  }

  void _takeKeys() {
    afterBuild(() {
      if (widget.takesKeys) _focus.requestFocus();
    });
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Focus(
      focusNode: _focus,
      onKeyEvent: (_, event) {
        if (event is KeyDownEvent && event.logicalKey == .escape) {
          widget.onEscape();
          return .handled;
        }
        return .ignored;
      },
      child: FloatingPanel(
        key: const Key('table query menu'),
        width: _menuWidth,
        constraints: const BoxConstraints(maxHeight: _menuHeight),
        padding: const .all(WsMetrics.space2),
        child: DefaultTextStyle.merge(
          style: uiStyle(ws.text),
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: [widget.child],
          ),
        ),
      ),
    );
  }
}

Menu queryMenu(List<MenuEntry> entries) => Menu(
  key: const Key('table query menu'),
  width: _menuWidth,
  entries: entries,
);

MenuRow queryChoice(
  VoidCallback close,
  IconData icon,
  String label,
  VoidCallback select, {
  bool checked = false,
}) => MenuRow(
  icon: icon,
  label: label,
  checked: checked,
  onTap: () {
    close();
    select();
  },
);

Widget _remove(BuildContext context, String key, VoidCallback onTap) =>
    TapButton(
      key: Key(key),
      label: 'Remove',
      onTap: onTap,
      child: Icon(LucideIcons.x, size: 14, color: context.ws.textMuted),
    );

class const SortMenu({
  super.key,
  required final List<BridgeField> fields,
  required final List<BridgeSort> sorts,
  required final void Function(String field, bool? descending) onSet,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final sortable = [
      for (final field in fields)
        if (field.kind != .file &&
            field.kind != .button &&
            field.kind != .agent)
          field,
    ];
    final sorted = {for (final sort in sorts) sort.field};
    final addable = [
      for (final field in sortable)
        if (!sorted.contains(field.id)) field,
    ];
    return queryMenu([
      for (final (at, sort) in sorts.indexed)
        if (fields.byId(sort.field) case final field?)
          MenuRow(
            icon: field.shown.icon,
            label: field.name,
            detail: sortDirection(field, sort),
            onTap: () => onSet(sort.field, !sort.descending),
            trailing: _remove(
              context,
              'remove sort $at',
              () => onSet(sort.field, null),
            ),
          ),
      if (addable.isNotEmpty) ...[
        if (sorts.isNotEmpty) const MenuDivider(),
        const MenuHeading('Add a sort'),
        for (final field in addable)
          MenuRow(
            icon: field.shown.icon,
            label: field.name,
            onTap: () => onSet(field.id, false),
          ),
      ],
    ]);
  }
}

class const CardFieldsMenu({
  super.key,
  required final List<BridgeField> fields,
  required final List<BridgeField> shown,
  required final bool custom,
  required final void Function(String? field, {bool on}) onSet,
  final VoidCallback? onAll,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ids = {for (final field in shown) field.id};
    return queryMenu([
      for (final field in fields)
        MenuRow(
          key: Key('card field ${field.id}'),
          icon: field.shown.icon,
          label: field.name,
          checked: ids.contains(field.id),
          onTap: () => onSet(field.id, on: !ids.contains(field.id)),
        ),
      if (custom) ...[
        const MenuDivider(),
        MenuRow(
          icon: LucideIcons.undo2,
          label: 'Default fields',
          onTap: () => onSet(null),
        ),
      ],
      if (onAll case final all?) ...[
        const MenuDivider(),
        MenuRow(
          icon: LucideIcons.layoutList,
          label: 'Fields of the Tables…',
          onTap: all,
        ),
      ],
    ]);
  }
}

enum _Choosing() {
  value,
  field,
  match,
}

class const FilterMenu({
  super.key,
  required final List<BridgeField> fields,
  required final List<BridgeFilter> filters,
  required final NumberFormat numbers,
  required final String locale,
  required final bool Function(BridgeField field) offersThisRow,
  required final void Function(int at, BridgeFilter? filter) onSet,
  required final VoidCallback onClose,
}) extends StatefulWidget {
  @override
  State<FilterMenu> createState() => _FilterMenuState();
}

class _FilterMenuState() extends State<FilterMenu> {
  int? _editing;
  var _editingOne = false;

  void _open(int? at) {
    setState(() {
      _editing = at;
      _editingOne = true;
    });
  }

  void _back() => setState(() => _editingOne = false);

  void _set(BridgeFilter? filter) {
    final count = widget.filters.length;
    final at = math.min(_editing ?? count, count);
    if (filter == null && at == count) return;
    _editing = filter == null ? null : at;
    widget.onSet(at, filter);
  }

  @override
  Widget build(BuildContext context) {
    if (_editingOne) {
      final at = _editing;
      return FilterEditor(
        fields: widget.fields,
        filter: at != null && at < widget.filters.length
            ? widget.filters[at]
            : null,
        numbers: widget.numbers,
        locale: widget.locale,
        offersThisRow: widget.offersThisRow,
        onSet: _set,
        onClose: widget.onClose,
        onBack: _back,
      );
    }
    final named = [
      for (final (at, filter) in widget.filters.indexed)
        if (filterLabel(
              filter,
              widget.fields,
              widget.numbers,
              shownDays(widget.locale),
            )
            case final label?)
          (at, label),
    ];
    return queryMenu([
      for (final (at, label) in named)
        MenuRow(
          label: label,
          onTap: () => _open(at),
          trailing: _remove(
            context,
            'remove filter $at',
            () => widget.onSet(at, null),
          ),
        ),
      if (widget.fields.isNotEmpty) ...[
        if (named.isNotEmpty) const MenuDivider(),
        MenuRow(
          icon: LucideIcons.plus,
          label: 'Add a filter',
          onTap: () => _open(null),
        ),
      ],
    ]);
  }
}

class const FilterEditor({
  super.key,
  required final List<BridgeField> fields,
  required final BridgeFilter? filter,
  required final NumberFormat numbers,
  required final String locale,
  required final bool Function(BridgeField field) offersThisRow,
  required final ValueChanged<BridgeFilter?> onSet,
  required final VoidCallback onClose,
  required final VoidCallback onBack,
}) extends StatefulWidget {
  @override
  State<FilterEditor> createState() => _FilterEditorState();
}

class _FilterEditorState() extends State<FilterEditor> {
  late BridgeField _field;
  late BridgeMatch _match;
  BridgeCell? _value;
  BridgeMovingDate? _moving;
  var _typed = TextEditingController();
  var _until = TextEditingController();

  var _replaced = false;
  final _typing = FocusNode(debugLabel: 'Filter value');
  final _typingUntil = FocusNode(debugLabel: 'Filter until');
  var _choosing = _Choosing.value;
  var _refused = false;
  var _dropTyped = false;

  List<BridgeMatch> _matchesOf(BridgeField field) =>
      switch (field.kind.valueKind) {
        .text => const [.contains, .is_, .empty, .notEmpty],
        .file => const [.notEmpty, .empty],
        .id => const [.is_, .contains],
        .select when field.several => const [
          .anyOf,
          .allOf,
          .noneOf,
          .empty,
          .notEmpty,
        ],
        .select => const [.is_, .isNot, .empty, .notEmpty],
        .date => const [
          .moving,
          .is_,
          .below,
          .above,
          .between,
          .empty,
          .notEmpty,
        ],
        .link when widget.offersThisRow(field) || _shownThisRow(field) =>
          const [.thisRow, .is_, .empty, .notEmpty],
        _ => const [.is_, .empty, .notEmpty],
      };

  bool _shownThisRow(BridgeField field) =>
      widget.filter?.field == field.id && widget.filter?.matches == .thisRow;

  String _matchLabel(BridgeMatch match) => switch (match) {
    .moving => 'is in',
    .above when _field.kind.valueKind == .date => 'is after',
    .below when _field.kind.valueKind == .date => 'is before',
    .contains => 'contains',
    .is_ => 'is',
    .empty => 'is empty',
    .notEmpty => 'is not empty',
    .between => 'is between',
    .isNot => 'is not',
    .above => 'is more than',
    .below => 'is less than',
    .thisRow => 'is this row',
    .anyOf => 'contains any of',
    .allOf => 'contains all of',
    .noneOf => 'contains none of',
  };

  bool get _several => matchesSeveral(_match);

  bool get _dated => switch (_match) {
    .above || .below || .between => _field.kind.valueKind == .date,
    _ => false,
  };

  bool get _types =>
      _match == .contains ||
      _dated ||
      (_match == .is_ &&
          switch (_field.kind.valueKind) {
            .text || .number || .formula || .id || .date => true,
            _ => false,
          });

  @override
  void initState() {
    super.initState();
    _load();
    _focusValue();
  }

  void _focusValue() {
    afterBuild(() {
      if (_types && _choosing == _Choosing.value) {
        _typing.requestFocus();
      }
    });
  }

  void _load() {
    final filter = widget.filter;
    final field = widget.fields.byId(filter?.field);
    if (filter == null || field == null) {
      _pick(widget.fields.title ?? widget.fields.first);
      return;
    }
    _field = field;
    _match = matchOf(field, filter.matches);
    _value = _several ? optionsValue(heldValues(filter.value)) : filter.value;
    _moving = filter.moving;
    _show(_shownText(filter.value), _shownDay(filter.until));
  }

  String _shownText(BridgeCell? value) => switch (value?.kind) {
    .number when _field.kind == .id =>
      '${_field.prefix}-${value!.number.toInt()}',
    .number => numberText(widget.numbers, value!.number),
    .date => _shownDay(value!.text),
    .text => value!.text ?? '',
    _ => '',
  };

  String _shownDay(String? stored) => switch (DateTime.tryParse(stored ?? '')) {
    final day? => shownDays(widget.locale).format(day),
    null => stored ?? '',
  };

  void _show(String text, [String until = '']) {
    for (final (field, shown) in [(_typed, text), (_until, until)]) {
      if (writeText(field, TextEditingValue(text: shown))) _replaced = true;
    }
  }

  void _pick(BridgeField field) {
    _field = field;
    _match = _matchesOf(field).first;
    _value = null;
    _moving = null;
    _show('');
    _refused = false;
  }

  @override
  void didUpdateWidget(FilterEditor old) {
    super.didUpdateWidget(old);
    final filter = widget.filter;
    if (filter == null && old.filter != null) {
      setState(() {
        _show('');
        _refused = false;
      });
    } else if (filter != null &&
        !sameContent(filter, old.filter) &&
        !sameContent(filter, _built())) {
      setState(_load);
    }
  }

  @override
  void dispose() {
    if (_types && !_dropTyped) _writeTyped();
    _typed.dispose();
    _until.dispose();
    _typing.dispose();
    _typingUntil.dispose();
    super.dispose();
  }

  BridgeCell? _parsed() {
    final typed = _typed.text.trim();
    if (typed.isEmpty) return null;
    if (_match == .contains) {
      return textValue(.text, typed);
    }
    switch (_field.kind.valueKind) {
      case .number || .formula:
        try {
          final number = widget.numbers.parse(typed).toDouble();
          return number.isFinite ? numberValue(number) : null;
        } on FormatException {
          return _field.kind == .formula ? textValue(.text, typed) : null;
        }
      case .id:
        final saved = widget.filter;
        return saved != null &&
                saved.field == _field.id &&
                typed == _shownText(saved.value)
            ? saved.value
            : textValue(.text, typed);
      case .date:
        return switch (_storedDay(_typed)) {
          final day? => textValue(.date, day),
          null => null,
        };
      default:
        return textValue(.text, typed);
    }
  }

  String? _storedDay(TextEditingController typed) =>
      switch (parseDay(typed.text.trim(), widget.locale)) {
        final day? => storedDays.format(day),
        null => null,
      };

  BridgeFilter? _built() {
    if (_match == .moving) {
      return switch (_moving) {
        final moving? => movingFilter(_field.id, moving),
        null => null,
      };
    }
    if (_match == .between) {
      final (from, until) = (_storedDay(_typed), _storedDay(_until));
      return from == null || until == null
          ? null
          : BridgeFilter(
              field: _field.id,
              matches: .between,
              value: textValue(.date, from),
              until: until,
            );
    }
    final needsValue =
        _several ||
        _types ||
        _match == .is_ ||
        _match == .isNot ||
        _match == .contains;
    final value = _types ? _parsed() : _value;
    if (needsValue && (value == null || value.kind == .empty)) {
      return null;
    }
    return BridgeFilter(
      field: _field.id,
      matches: _match,
      value: needsValue ? value : null,
    );
  }

  void _commit() {
    final built = _built();
    if (built != null && !sameContent(built, widget.filter)) {
      widget.onSet(built);
    }
  }

  void _writeTyped() {
    if (_typed.text.trim().isNotEmpty) return _commit();
    final saved = widget.filter;
    if (saved != null &&
        saved.value != null &&
        saved.field == _field.id &&
        saved.matches == _match) {
      widget.onSet(null);
    }
  }

  void _submit() {
    final typed = _typed.text.trim().isNotEmpty;
    final open = _match == .between && _until.text.trim().isEmpty;
    setState(
      () => _refused =
          typed && (open ? _storedDay(_typed) == null : _built() == null),
    );
    _writeTyped();
    (open && typed && !_refused ? _typingUntil : _typing).requestFocus();
  }

  Widget _dropdown(Key key, String label, _Choosing choosing) {
    final ws = context.ws;
    return TapButton(
      key: key,
      expanded: _choosing == choosing,
      onTap: () {
        setState(
          () => _choosing = _choosing == choosing ? _Choosing.value : choosing,
        );
        _focusValue();
      },
      child: Container(
        height: 26,
        padding: const .symmetric(horizontal: WsMetrics.space2),
        decoration: roundedBox(null, border: ws.border),
        child: Row(
          mainAxisSize: .min,
          children: [
            Flexible(child: Text(label, maxLines: 1, overflow: .ellipsis)),
            const SizedBox(width: WsMetrics.space1),
            Icon(LucideIcons.chevronDown, size: 12, color: ws.textFaint),
          ],
        ),
      ),
    );
  }

  Widget _typedField(
    String key,
    TextEditingController typed,
    FocusNode focus,
    String hint,
  ) {
    final ws = context.ws;
    return Container(
      height: 28,
      alignment: .centerLeft,
      padding: const .symmetric(horizontal: WsMetrics.space2),
      decoration: roundedBox(ws.card, border: ws.borderStrong),
      child: TextField(
        key: Key(key),
        controller: typed,
        focusNode: focus,
        textInputAction: .done,
        onSubmitted: (_) => _submit(),
        onChanged: (_) {
          if (_refused) setState(() => _refused = false);
        },
        style: uiStyle(ws.text),
        decoration: .collapsed(
          hintText: hint,
          hintStyle: TextStyle(color: ws.textFaint),
        ),
      ),
    );
  }

  Widget _values() {
    final ws = context.ws;
    if (_types) {
      return Padding(
        padding: const .all(WsMetrics.space1),
        child: Column(
          crossAxisAlignment: .start,
          mainAxisSize: .min,
          children: [
            _typedField('filter value', _typed, _typing, 'Value'),
            if (_match == .between) ...[
              const SizedBox(height: WsMetrics.space1),
              _typedField('filter until', _until, _typingUntil, 'and'),
            ],
            if (_refused)
              Padding(
                padding: const .only(top: WsMetrics.space1),
                child: Text(switch (_field.kind.valueKind) {
                  .date => 'This is not a date.',
                  _ => 'This is not a number.',
                }, style: smallStyle(ws.danger)),
              ),
          ],
        ),
      );
    }
    if (_several) {
      return _choices([
        for (final option in _field.options)
          MenuRow.custom(
            leading: CellCheckbox(
              checked: heldValues(_value).contains(option.id),
            ),
            child: OptionTag(option),
            onTap: () => _toggle(option.id),
          ),
      ]);
    }
    if (_match == .moving) {
      return _choices([
        for (final moving in BridgeMovingDate.values)
          MenuRow(
            label: movingDateName(moving),
            checked: moving == _moving,
            onTap: () => _choose(() => _moving = moving),
          ),
        const MenuDivider(),
        for (final (label, match) in const [
          ('Before…', BridgeMatch.below),
          ('After…', BridgeMatch.above),
          ('Between…', BridgeMatch.between),
        ])
          MenuRow(label: label, onTap: () => _choose(() => _match = match)),
      ]);
    }
    if (_match != .is_ && _match != .isNot) return const SizedBox.shrink();
    final choices = _field.kind == .checkbox
        ? [
            for (final (checked, label) in const [
              (true, 'Ticked'),
              (false, 'Not ticked'),
            ])
              MenuRow(
                label: label,
                checked: _value?.checked == checked,
                onTap: () => _choose(() => _value = checkedValue(checked)),
              ),
          ]
        : [
            for (final option in _field.options)
              MenuRow.custom(
                child: OptionTag(option),
                checked: _value?.text == option.id,
                onTap: () =>
                    _choose(() => _value = textValue(.select, option.id)),
              ),
          ];
    return _choices(choices);
  }

  void _toggle(String option) {
    setState(() => _value = toggledValue(_field, _value, option));
    if (_built() != null) return _commit();
    if (widget.filter != null) widget.onSet(null);
  }

  Widget _choices(List<MenuEntry> entries) =>
      Flexible(child: Menu(framed: false, entries: entries));

  void _choose(VoidCallback change) {
    setState(() {
      change();
      _choosing = _Choosing.value;
    });
    _focusValue();
    _commit();
  }

  @override
  Widget build(BuildContext context) {
    if (_replaced) {
      _replaced = false;
      _typed = adoptController(_typed);
      _until = adoptController(_until);
    }
    return _Panel(
      takesKeys: !_types || _choosing != _Choosing.value,
      onEscape: () {
        _dropTyped = true;
        widget.onClose();
      },
      child: Flexible(
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .stretch,
          children: [
            Menu(
              framed: false,
              keys: false,
              entries: [
                MenuRow(
                  icon: LucideIcons.arrowLeft,
                  label: 'All filters',
                  onTap: widget.onBack,
                ),
                const MenuDivider(),
              ],
            ),
            Padding(
              padding: const .all(WsMetrics.space1),
              child: Row(
                children: [
                  Flexible(
                    child: _dropdown(
                      const Key('filter field'),
                      _field.name,
                      .field,
                    ),
                  ),
                  const SizedBox(width: WsMetrics.space2),
                  Flexible(
                    child: _dropdown(
                      const Key('filter match'),
                      _matchLabel(_match),
                      .match,
                    ),
                  ),
                ],
              ),
            ),
            switch (_choosing) {
              _Choosing.field => _choices([
                for (final field in widget.fields)
                  MenuRow(
                    icon: field.shown.icon,
                    label: field.name,
                    checked: field.id == _field.id,
                    onTap: () => _choose(() {
                      if (field.id != _field.id) _pick(field);
                    }),
                  ),
              ]),
              _Choosing.match => _choices([
                for (final match in _matchesOf(_field))
                  MenuRow(
                    label: _matchLabel(match),
                    checked: match == _match,
                    onTap: () => _choose(() => _match = match),
                  ),
              ]),
              _Choosing.value => _values(),
            },
            if (widget.filter != null)
              Menu(
                framed: false,
                keys: false,
                entries: [
                  const MenuDivider(),
                  MenuRow(
                    icon: LucideIcons.trash,
                    label: 'Delete the filter',
                    onTap: () {
                      _dropTyped = true;
                      widget.onSet(null);
                      widget.onClose();
                    },
                  ),
                ],
              ),
          ],
        ),
      ),
    );
  }
}
