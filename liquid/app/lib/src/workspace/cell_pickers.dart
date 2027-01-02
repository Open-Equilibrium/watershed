import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../after_build.dart';
import '../controls.dart';
import '../format.dart';
import '../owns.dart';
import '../menu.dart';
import '../pasted_keys/name_text.dart';
import '../rust/api/database.dart';
import '../search_menu.dart';
import '../told.dart';
import '../session/thread_search.dart' show holdsWords, searchWords;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'ai_value.dart';
import 'cell_values.dart';
import 'table_cells.dart';

export 'cell_values.dart' show parseDay, shownDays, storedDays;

List<BridgeOption> optionsFor(BridgeField field, String typed) => [
  for (final option in field.options)
    if (option.name.toLowerCase().contains(typed.trim().toLowerCase())) option,
];

class const SelectPicker({
  super.key,
  required final BridgeField field,
  required final TextEditingController text,
  required final ValueChanged<BridgeOption> onPick,
  required final ValueChanged<String> onCreate,
  required final VoidCallback onClose,
  required final ValueChanged<bool> onTab,
  final void Function(KeyEventResult Function(KeyEvent event)? keys)? onKeys,
  final BridgeAiMark? mark,
  final VoidCallback? onClear,
  final List<String>? chosen,
  final String? current,
}) extends StatefulWidget {
  static const _filterHeight = 34.0;
  static const _labelHeight = 22.0;

  static double heightFor(
    int options, {
    BridgeAiMark? mark,
    bool several = false,
  }) =>
      (several ? 2 : 1) * _filterHeight +
      2 * WsMetrics.space2 +
      (mark == null ? _labelHeight : MarkNote.heightOf(mark)) +
      (options + (mark?.state == .filled ? 1 : 0)) * WsMetrics.rowMenu;

  @override
  State<SelectPicker> createState() => _SelectPickerState();
}

class _SelectPickerState() extends State<SelectPicker> with Owns {
  TextEditingController get _text => widget.text;
  late final _focus = own(
    FocusNode(debugLabel: 'Select picker', onKeyEvent: _key),
  );
  var _chosen = 0;

  @override
  void initState() {
    super.initState();
    listen(_text, _filtered);
    widget.onKeys?.call((event) => _key(_focus, event));
    afterBuild(_focus.requestFocus);
  }

  void _filtered() => _choose(0);

  void _choose(int index) => setState(() => _chosen = index);

  @override
  void dispose() {
    widget.onKeys?.call(null);
    super.dispose();
  }

  String get _typed => _text.text.trim();

  List<BridgeOption> get _options => optionsFor(widget.field, _typed);

  bool get _creates =>
      _typed.isNotEmpty &&
      !widget.field.options.any(
        (option) => option.name.toLowerCase() == _typed.toLowerCase(),
      );

  bool get _clears =>
      _typed.isEmpty && widget.onClear != null && widget.mark?.state == .filled;

  List<BridgeOption> get _held => [
    for (final option in widget.field.options)
      if (widget.chosen?.contains(option.id) ?? false) option,
  ];

  int get _count => _options.length + (_creates || _clears ? 1 : 0);

  void _take(int index) {
    final options = _options;
    if (index < options.length) {
      if (widget.chosen != null) _text.clear();
      widget.onPick(options[index]);
    } else if (_clears) {
      widget.onClear!();
    } else if (_creates) {
      final name = _typed;
      if (widget.chosen != null) _text.clear();
      widget.onCreate(name);
    }
  }

  Picker get _keys => Picker(
    count: _count,
    chosen: _chosen,
    onChoose: _choose,
    onTake: _take,
    before: {
      0: switch (widget.mark) {
        final mark? => markEntry(mark),
        null => MenuHeading(
          widget.chosen == null
              ? 'Choose an option or create one'
              : 'Choose options or create one',
        ),
      },
    },
    field: _text,
    onEscape: widget.onClose,
  );

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event.logicalKey == .backspace &&
        event is KeyDownEvent &&
        _text.text.isEmpty) {
      final last = _held.lastOrNull;
      if (last == null) return .ignored;
      widget.onPick(last);
      return .handled;
    }
    if (event.logicalKey != .tab) return _keys.key(event);
    if (event is KeyUpEvent || !_text.value.composing.isCollapsed) {
      return .ignored;
    }
    widget.onTab(HardwareKeyboard.instance.isShiftPressed);
    return .handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final options = _options;
    return FloatingPanel(
      key: const Key('select picker'),
      width: widget.mark?.chances.isEmpty ?? true ? 240 : 300,
      child: Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        children: [
          if (_held.isNotEmpty)
            Padding(
              key: const Key('chosen options'),
              padding: const .fromLTRB(
                WsMetrics.space3,
                WsMetrics.space2,
                WsMetrics.space3,
                0,
              ),
              child: OptionTags(_held, wrap: true),
            ),
          Container(
            height: SelectPicker._filterHeight,
            padding: const .symmetric(horizontal: WsMetrics.space3),
            alignment: .centerLeft,
            decoration: ruledBox(ws, ws.subtle),
            child: Semantics(
              label: 'Option',
              child: NameText(
                controller: _text,
                focusNode: _focus,
                selectAllOnFocus: false,
                style: uiStyle(ws.text),
                decoration: const .collapsed(hintText: null),
              ),
            ),
          ),
          Flexible(
            child: _keys.menu(
              (index, take) => .custom(
                label: index < options.length
                    ? [
                        options[index].name,
                        if (widget.current == options[index].id ||
                            (widget.chosen?.contains(options[index].id) ??
                                false))
                          'selected',
                      ].join(', ')
                    : _clears
                    ? 'Clear'
                    : 'Create $_typed',
                leading: widget.chosen == null || index >= options.length
                    ? null
                    : CellCheckbox(
                        checked: widget.chosen!.contains(options[index].id),
                      ),
                child: index < options.length
                    ? Row(
                        spacing: WsMetrics.space2,
                        children: [
                          Expanded(
                            child: Align(
                              alignment: .centerLeft,
                              child: OptionTag(options[index]),
                            ),
                          ),
                          if (chanceOf(widget.mark, options[index].id)
                              case final percent?)
                            ChanceBar(percent),
                        ],
                      )
                    : _clears
                    ? Row(
                        spacing: WsMetrics.space2,
                        children: [
                          Icon(LucideIcons.x, size: 14, color: ws.textMuted),
                          const Text('Clear'),
                        ],
                      )
                    : Row(
                        spacing: WsMetrics.space2,
                        children: [
                          const Text('Create'),
                          Flexible(
                            child: OptionTag(
                              BridgeOption(
                                id: '',
                                name: _typed,
                                color: nextColor(widget.field),
                              ),
                            ),
                          ),
                        ],
                      ),
                onTap: take,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class const DatePicker({
  final bool allowTime = false,
  final String? held,
  super.key,
  required final TextEditingController text,
  required final String locale,
  required final ValueChanged<String?> onPick,
  required final void Function(String? date, String typed) onEnter,
  required final VoidCallback onClose,
  required final ValueChanged<bool> onTab,
  final void Function(KeyEventResult Function(KeyEvent event)? keys)? onKeys,
}) extends StatefulWidget {
  static const _fieldHeight = 30.0;
  static const _monthHeight = 30.0;
  static const _weekdaysHeight = 22.0;
  static const _weekHeight = 30.0;
  static const _clearHeight = 30.0;

  static const height =
      2 * WsMetrics.space2 +
      _fieldHeight +
      6 +
      _monthHeight +
      _weekdaysHeight +
      6 * _weekHeight +
      2 * _fieldHeight +
      6 +
      WsMetrics.space2 +
      1 +
      _clearHeight;

  @override
  State<DatePicker> createState() => _DatePickerState();
}

class _DatePickerState() extends State<DatePicker> with Owns {
  TextEditingController get _text => widget.text;
  late final _focus = own(
    FocusNode(debugLabel: 'Date picker', onKeyEvent: _key),
  );

  bool _invalid = false;
  String get _check => widget.allowTime
      ? 'Check the date, time (00:00–23:59) and time zone.'
      : 'Check the date.';
  var _choosing = false;

  DateTime get _today {
    final now = DateTime.now();
    return .utc(now.year, now.month, now.day);
  }

  String? _dated({DateTime? move}) {
    final stored = dateInput(
      _text.text,
      widget.locale,
      held: widget.held,
      move: move,
    );
    return widget.allowTime
        ? stored
        : move == null
        ? stored?.split('T').first
        : storedDays.format(move);
  }

  String? get _value => _dated();
  DateTime? get _day => civilDay(_value);

  void _show(String value, {bool select = false}) {
    final format = shownDays(widget.locale);
    final text = dateText(value, format, editing: true);
    final start =
        format.format(DateTime.parse(value.split('T').first)).length + 1;
    final end = text.split(' [').first.length;
    _text.value = TextEditingValue(
      text: text,
      selection: TextSelection(
        baseOffset: select ? start : end,
        extentOffset: end,
      ),
    );
    _focus.requestFocus();
  }

  Widget _zones(String value) => SearchMenu(
    searchKey: const Key('find time zone'),
    hint: 'Find a time zone',
    onClose: () => _chooseZone(false),
    find: (typed) => Found([
      for (final place in timeZones())
        if (holdsWords(place.replaceAll('_', ' '), searchWords(typed)))
          MenuRow(
            label: place,
            checked: value.endsWith('[$place]'),
            onTap: () {
              _chooseZone(false);
              _show("${value.split('[').first}[$place]");
            },
          ),
    ]),
  );

  void _chooseZone(bool choosing) {
    setState(() => _choosing = choosing);
    if (!choosing) _focus.requestFocus();
  }

  Widget _time(BuildContext context) {
    final value = _value;
    final day = storedDays.format(_day ?? _today);
    final zone = value?.split('[').lastOrNull?.replaceAll(']', '');
    final timed = value != null && value.contains('[');
    final ws = context.ws;
    return Column(
      children: [
        SizedBox(
          height: DatePicker._fieldHeight,
          child: Row(
            children: [
              const Expanded(child: Text('Time')),
              TextButton(
                onPressed: !timed && deviceZone().isEmpty
                    ? null
                    : () => _show(
                        timed ? value : '${day}T09:00[${deviceZone()}]',
                        select: true,
                      ),
                child: Text(
                  timed
                      ? formatClock(
                          DateTime.parse("${value.split('[').first}Z"),
                        )
                      : deviceZone().isEmpty
                      ? 'Type a zone'
                      : 'Add time',
                  style: uiStyle(ws.text),
                ),
              ),
              if (timed)
                IconButton(
                  tooltip: 'Remove time',
                  onPressed: () => _show(day),
                  icon: Icon(LucideIcons.x, size: 14, color: ws.textFaint),
                ),
            ],
          ),
        ),
        if (timed)
          SizedBox(
            height: DatePicker._fieldHeight,
            child: Row(
              children: [
                const Expanded(child: Text('Time zone')),
                Flexible(
                  child: GhostButton(
                    label: zonePlace(zone!),
                    icon: LucideIcons.chevronDown,
                    onPressed: () => _chooseZone(true),
                  ),
                ),
              ],
            ),
          ),
      ],
    );
  }

  @override
  void initState() {
    super.initState();
    listen(_text, _typed);
    widget.onKeys?.call((event) => _key(_focus, event));
    afterBuild(_focus.requestFocus);
  }

  void _typed() => setState(() => _invalid = false);

  @override
  void dispose() {
    widget.onKeys?.call(null);
    super.dispose();
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent || !_text.value.composing.isCollapsed) {
      return .ignored;
    }
    if ((event.logicalKey == .enter ||
            event.logicalKey == .numpadEnter ||
            event.logicalKey == .tab) &&
        _text.text.trim().isNotEmpty &&
        _value == null) {
      setState(() => _invalid = true);
    }
    switch (event.logicalKey) {
      case .arrowDown || .arrowUp:
        final by = event.logicalKey == .arrowDown ? 1 : -1;
        final day = (_day ?? _today).add(Duration(days: by));
        _show(storedDays.format(day) + (_value?.substring(10) ?? ''));
      case .enter || .numpadEnter:
        if (event is! KeyRepeatEvent) widget.onEnter(_value, _text.text.trim());
      case .escape:
        widget.onClose();
      case .tab:
        widget.onTab(HardwareKeyboard.instance.isShiftPressed);
      default:
        return .ignored;
    }
    return .handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final value = _value;
    if (_choosing && value != null) {
      return FloatingPanel(
        width: 244,
        constraints: const BoxConstraints(maxHeight: DatePicker.height),
        child: _zones(value),
      );
    }
    return FloatingPanel(
      key: const Key('date picker'),
      width: 244,
      child: SingleChildScrollView(
        padding: const .all(WsMetrics.space2),
        child: DefaultTextStyle.merge(
          style: uiStyle(ws.text),
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: [
              Container(
                height: DatePicker._fieldHeight,
                margin: const .fromLTRB(2, 2, 2, WsMetrics.space1),
                padding: const .symmetric(horizontal: WsMetrics.space2),
                alignment: .centerLeft,
                decoration: roundedBox(ws.card, border: ws.accent, width: 1.5),
                child: Semantics(
                  label: 'Date',
                  child: TextField(
                    contextMenuBuilder: fieldToolbar,
                    controller: _text,
                    focusNode: _focus,
                    selectAllOnFocus: false,
                    style: uiStyle(ws.text),
                    decoration: const .collapsed(hintText: null),
                  ),
                ),
              ),
              if (_invalid)
                Told(_check, child: Text(_check, style: smallStyle(ws.danger))),
              MonthDays(
                locale: widget.locale,
                day: _day,
                onDay: (day) {
                  if (_dated(move: day) case final date?) widget.onPick(date);
                },
              ),
              Divider(height: 1, thickness: 1, color: ws.border),
              const SizedBox(height: WsMetrics.space2),
              if (widget.allowTime)
                Padding(
                  padding: const .symmetric(horizontal: WsMetrics.space2),
                  child: _time(context),
                ),
              _Hovered(
                onTap: () => widget.onPick(null),
                alignment: .centerLeft,
                height: DatePicker._clearHeight,
                child: Text('Clear', style: TextStyle(color: ws.textMuted)),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class const MonthDays({
  super.key,
  required final String locale,
  required final DateTime? day,
  required final ValueChanged<DateTime> onDay,
  final DateTime? from,
  final DateTime? until,
}) extends StatefulWidget {
  @override
  State<MonthDays> createState() => _MonthDaysState();
}

class _MonthDaysState() extends State<MonthDays> {
  late DateTime _month = _monthOf(widget.day ?? .now());

  static DateTime _monthOf(DateTime day) => .utc(day.year, day.month);

  @override
  void didUpdateWidget(MonthDays old) {
    super.didUpdateWidget(old);
    final day = widget.day;
    if (day != null && day != old.day) _month = _monthOf(day);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final MonthDays(:day, :from, :until) = widget;
    final symbols = DateFormat(null, widget.locale).dateSymbols;
    final first = MaterialLocalizations.of(context).firstDayOfWeekIndex;
    final lead = (_month.weekday % 7 - first + 7) % 7;
    final length = DateTime(_month.year, _month.month + 1, 0).day;
    final weeks = ((lead + length) / 7).ceil();
    Widget step(Key key, IconData icon, int by) => TapButton(
      key: key,
      focusable: false,
      label: by < 0 ? 'Previous month' : 'Next month',
      onTap: () =>
          setState(() => _month = .utc(_month.year, _month.month + by)),
      child: Padding(
        padding: const .all(WsMetrics.space1),
        child: Icon(icon, size: 14, color: ws.textFaint),
      ),
    );
    final now = DateTime.now();
    Widget dayCell(DateTime day) {
      final today = DateUtils.isSameDay(now, day);
      final on = day == widget.day || day == from || day == until;
      final between =
          from != null &&
          until != null &&
          day.isAfter(from) &&
          day.isBefore(until);
      return _Hovered(
        key: ValueKey('day ${storedDays.format(day)}'),
        onTap: () => widget.onDay(day),
        selected: on,
        color: on
            ? ws.accent
            : between
            ? ws.selected
            : null,
        child: Text(
          '${day.day}',
          semanticsLabel:
              '${today ? "Today, " : ""}${shownDays(widget.locale).format(day)}',
          style: smallStyle(
            on
                ? ws.onAccent
                : day.month == _month.month
                ? ws.text
                : ws.textFaint,
          ).copyWith(decoration: today ? TextDecoration.underline : null),
        ),
      );
    }

    return Column(
      mainAxisSize: .min,
      children: [
        SizedBox(
          height: DatePicker._monthHeight,
          child: Padding(
            padding: const .symmetric(horizontal: WsMetrics.space2),
            child: Row(
              children: [
                Expanded(
                  child: Text(
                    DateFormat.yMMMM(widget.locale).format(_month),
                    style: const TextStyle(
                      fontSize: WsMetrics.fsCompact,
                      fontWeight: WsMetrics.fwMedium,
                    ),
                  ),
                ),
                step(const Key('previous month'), LucideIcons.chevronLeft, -1),
                step(const Key('next month'), LucideIcons.chevronRight, 1),
              ],
            ),
          ),
        ),
        Padding(
          padding: const .fromLTRB(
            WsMetrics.space2,
            0,
            WsMetrics.space2,
            WsMetrics.space2,
          ),
          child: Column(
            children: [
              SizedBox(
                height: DatePicker._weekdaysHeight,
                child: Row(
                  children: [
                    for (var at = 0; at < 7; at++)
                      Expanded(
                        child: Center(
                          child: Text(
                            _weekday(
                              symbols.STANDALONESHORTWEEKDAYS[(first + at) % 7],
                            ),
                            style: smallStyle(ws.textFaint),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
              for (var week = 0; week < weeks; week++)
                SizedBox(
                  height: DatePicker._weekHeight,
                  child: Row(
                    children: [
                      for (var at = 0; at < 7; at++)
                        Expanded(
                          child: Padding(
                            padding: const .all(1),
                            child: dayCell(
                              .utc(
                                _month.year,
                                _month.month,
                                1 - lead + week * 7 + at,
                              ),
                            ),
                          ),
                        ),
                    ],
                  ),
                ),
            ],
          ),
        ),
      ],
    );
  }

  static String _weekday(String name) {
    final letters = name.replaceAll('.', '');
    return letters.length > 2 ? letters.substring(0, 2) : letters;
  }
}

class const _Hovered({
  super.key,
  required final VoidCallback onTap,
  required final Widget child,
  final Color? color,
  final AlignmentGeometry alignment = .center,
  final double? height,
  final bool? selected,
}) extends StatefulWidget {
  @override
  State<_Hovered> createState() => _HoveredState();
}

class _HoveredState() extends State<_Hovered> {
  var _hovered = false;

  @override
  Widget build(BuildContext context) => MouseRegion(
    onEnter: (_) => setState(() => _hovered = true),
    onExit: (_) => setState(() => _hovered = false),
    child: TapButton(
      focusable: false,
      selected: widget.selected,
      onTap: widget.onTap,
      child: Container(
        height: widget.height,
        padding: widget.alignment == .center
            ? null
            : const .symmetric(horizontal: WsMetrics.space3),
        alignment: widget.alignment,
        decoration: roundedBox(
          widget.color ?? (_hovered ? context.ws.hover : null),
        ),
        child: widget.child,
      ),
    ),
  );
}
