import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../after_build.dart';
import '../controls.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'cell_values.dart';
import 'table_cells.dart';

export 'cell_values.dart' show parseDay, shownDays, storedDays;

int nextColor(BridgeField field) =>
    ((field.options.lastOrNull?.color ?? -1) + 1) % 10;

List<BridgeOption> optionsFor(BridgeField field, String typed) => [
  for (final option in field.options)
    if (option.name.toLowerCase().contains(typed.trim().toLowerCase())) option,
];

class SelectPicker extends StatefulWidget {
  const SelectPicker({
    super.key,
    required this.field,
    required this.text,
    required this.onPick,
    required this.onCreate,
    required this.onClose,
    required this.onTab,
    this.onKeys,
    this.chosen,
  });

  final BridgeField field;
  final List<String>? chosen;

  final TextEditingController text;
  final ValueChanged<BridgeOption> onPick;
  final ValueChanged<String> onCreate;
  final VoidCallback onClose;

  final ValueChanged<bool> onTab;
  final void Function(KeyEventResult Function(KeyEvent event)? keys)? onKeys;

  static const _filterHeight = 34.0;
  static const _labelHeight = 22.0;

  static double heightFor(int options, {bool several = false}) =>
      (several ? 2 : 1) * _filterHeight +
      2 * WsMetrics.space2 +
      _labelHeight +
      options * WsMetrics.rowMenu;

  @override
  State<SelectPicker> createState() => _SelectPickerState();
}

class _SelectPickerState extends State<SelectPicker> {
  TextEditingController get _text => widget.text;
  late final _focus = FocusNode(debugLabel: 'Select picker', onKeyEvent: _key);
  var _chosen = 0;

  @override
  void initState() {
    super.initState();
    _text.addListener(_filtered);
    widget.onKeys?.call((event) => _key(_focus, event));
    afterBuild(_focus.requestFocus);
  }

  void _filtered() => _choose(0);

  void _choose(int index) => setState(() => _chosen = index);

  @override
  void dispose() {
    _text.removeListener(_filtered);
    widget.onKeys?.call(null);
    _focus.dispose();
    super.dispose();
  }

  String get _typed => _text.text.trim();

  List<BridgeOption> get _options => optionsFor(widget.field, _typed);

  bool get _creates =>
      _typed.isNotEmpty &&
      !widget.field.options.any(
        (option) => option.name.toLowerCase() == _typed.toLowerCase(),
      );

  List<BridgeOption> get _held => [
    for (final option in widget.field.options)
      if (widget.chosen?.contains(option.id) ?? false) option,
  ];

  int get _count => _options.length + (_creates ? 1 : 0);

  void _take(int index) {
    final options = _options;
    if (index < options.length) {
      if (widget.chosen != null) _text.clear();
      widget.onPick(options[index]);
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
      0: MenuHeading(
        widget.chosen == null
            ? 'Choose an option or create one'
            : 'Choose options or create one',
      ),
    },
    field: _text,
    onEscape: widget.onClose,
  );

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event.logicalKey == LogicalKeyboardKey.backspace &&
        event is KeyDownEvent &&
        _text.text.isEmpty) {
      final last = _held.lastOrNull;
      if (last == null) return KeyEventResult.ignored;
      widget.onPick(last);
      return KeyEventResult.handled;
    }
    if (event.logicalKey != LogicalKeyboardKey.tab) return _keys.key(event);
    if (event is KeyUpEvent || !_text.value.composing.isCollapsed) {
      return KeyEventResult.ignored;
    }
    widget.onTab(HardwareKeyboard.instance.isShiftPressed);
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final options = _options;
    return FloatingPanel(
      key: const Key('select picker'),
      width: 240,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (_held.isNotEmpty)
            Padding(
              key: const Key('chosen options'),
              padding: const EdgeInsets.fromLTRB(
                WsMetrics.space3,
                WsMetrics.space2,
                WsMetrics.space3,
                0,
              ),
              child: OptionTags(_held, wrap: true),
            ),
          Container(
            height: SelectPicker._filterHeight,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
            alignment: Alignment.centerLeft,
            decoration: ruledBox(ws, ws.subtle),
            child: TextField(
              controller: _text,
              focusNode: _focus,
              selectAllOnFocus: false,
              style: uiStyle(ws.text),
              decoration: const InputDecoration.collapsed(hintText: null),
            ),
          ),
          Flexible(
            child: _keys.menu(
              (index, take) => MenuRow.custom(
                leading: widget.chosen == null || index >= options.length
                    ? null
                    : CellCheckbox(
                        checked: widget.chosen!.contains(options[index].id),
                      ),
                child: index < options.length
                    ? Align(
                        alignment: Alignment.centerLeft,
                        child: OptionTag(options[index]),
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

class DatePicker extends StatefulWidget {
  const DatePicker({
    super.key,
    required this.text,
    required this.locale,
    required this.onDay,
    required this.onEnter,
    required this.onClear,
    required this.onClose,
    required this.onTab,
    this.onKeys,
  });

  final TextEditingController text;

  final String locale;
  final ValueChanged<DateTime> onDay;
  final VoidCallback onEnter;
  final VoidCallback onClear;
  final VoidCallback onClose;

  final ValueChanged<bool> onTab;
  final void Function(KeyEventResult Function(KeyEvent event)? keys)? onKeys;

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
      6 +
      WsMetrics.space2 +
      1 +
      _clearHeight;

  @override
  State<DatePicker> createState() => _DatePickerState();
}

class _DatePickerState extends State<DatePicker> {
  TextEditingController get _text => widget.text;
  late final _focus = FocusNode(debugLabel: 'Date picker', onKeyEvent: _key);

  late DateTime _month = _monthOf(_day ?? _today);

  DateTime get _today {
    final now = DateTime.now();
    return DateTime(now.year, now.month, now.day);
  }

  static DateTime _monthOf(DateTime day) => DateTime(day.year, day.month);

  DateTime? get _day => parseDay(_text.text, widget.locale);

  @override
  void initState() {
    super.initState();
    _text.addListener(_typed);
    widget.onKeys?.call((event) => _key(_focus, event));
    afterBuild(_focus.requestFocus);
  }

  void _typed() => setState(() {
    if (_day case final day?) _month = _monthOf(day);
  });

  @override
  void dispose() {
    _text.removeListener(_typed);
    widget.onKeys?.call(null);
    _focus.dispose();
    super.dispose();
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (event is KeyUpEvent || !_text.value.composing.isCollapsed) {
      return KeyEventResult.ignored;
    }
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown || LogicalKeyboardKey.arrowUp:
        final by = event.logicalKey == LogicalKeyboardKey.arrowDown ? 1 : -1;
        final from = _day ?? _today;
        final shown = shownDays(widget.locale)
            .format(DateTime(from.year, from.month, from.day + by));
        _text.value = TextEditingValue(
          text: shown,
          selection: TextSelection.collapsed(offset: shown.length),
        );
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        if (event is! KeyRepeatEvent) widget.onEnter();
      case LogicalKeyboardKey.escape:
        widget.onClose();
      case LogicalKeyboardKey.tab:
        widget.onTab(HardwareKeyboard.instance.isShiftPressed);
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final chosen = _day;
    final symbols = DateFormat(null, widget.locale).dateSymbols;
    final first = MaterialLocalizations.of(context).firstDayOfWeekIndex;
    final lead = (_month.weekday % 7 - first + 7) % 7;
    final length = DateTime(_month.year, _month.month + 1, 0).day;
    final weeks = ((lead + length) / 7).ceil();
    Widget step(Key key, IconData icon, int by) => GestureDetector(
      key: key,
      behavior: HitTestBehavior.opaque,
      onTap: () =>
          setState(() => _month = DateTime(_month.year, _month.month + by)),
      child: Padding(
        padding: const EdgeInsets.all(WsMetrics.space1),
        child: Icon(icon, size: 14, color: ws.textFaint),
      ),
    );
    Widget dayCell(DateTime day) {
      final on = day == chosen;
      return _Hovered(
        key: ValueKey('day ${storedDays.format(day)}'),
        onTap: () => widget.onDay(day),
        color: on ? ws.accent : null,
        child: Text(
          '${day.day}',
          style: smallStyle(
            on
                ? ws.onAccent
                : day.month == _month.month
                ? ws.text
                : ws.textFaint,
          ),
        ),
      );
    }

    return FloatingPanel(
      key: const Key('date picker'),
      width: 244,
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(WsMetrics.space2),
        child: DefaultTextStyle.merge(
          style: uiStyle(ws.text),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Container(
                height: DatePicker._fieldHeight,
                margin: const EdgeInsets.fromLTRB(2, 2, 2, WsMetrics.space1),
                padding: const EdgeInsets.symmetric(
                  horizontal: WsMetrics.space2,
                ),
                alignment: Alignment.centerLeft,
                decoration: roundedBox(ws.card, border: ws.accent, width: 1.5),
                child: TextField(
                  controller: _text,
                  focusNode: _focus,
                  selectAllOnFocus: false,
                  style: uiStyle(ws.text),
                  decoration: const InputDecoration.collapsed(hintText: null),
                ),
              ),
              SizedBox(
                height: DatePicker._monthHeight,
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: WsMetrics.space2,
                  ),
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
                      step(
                        const Key('previous month'),
                        LucideIcons.chevronLeft,
                        -1,
                      ),
                      step(
                        const Key('next month'),
                        LucideIcons.chevronRight,
                        1,
                      ),
                    ],
                  ),
                ),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(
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
                                    symbols.STANDALONESHORTWEEKDAYS[(first +
                                            at) %
                                        7],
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
                                  padding: const EdgeInsets.all(1),
                                  child: dayCell(
                                    DateTime(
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
              Divider(height: 1, thickness: 1, color: ws.border),
              const SizedBox(height: WsMetrics.space2),
              _Hovered(
                onTap: widget.onClear,
                alignment: Alignment.centerLeft,
                height: DatePicker._clearHeight,
                child: Text('Clear', style: TextStyle(color: ws.textMuted)),
              ),
            ],
          ),
        ),
      ),
    );
  }

  static String _weekday(String name) {
    final letters = name.replaceAll('.', '');
    return letters.length > 2 ? letters.substring(0, 2) : letters;
  }
}

class _Hovered extends StatefulWidget {
  const _Hovered({
    super.key,
    required this.onTap,
    required this.child,
    this.color,
    this.alignment = Alignment.center,
    this.height,
  });

  final VoidCallback onTap;
  final Widget child;
  final Color? color;
  final AlignmentGeometry alignment;
  final double? height;

  @override
  State<_Hovered> createState() => _HoveredState();
}

class _HoveredState extends State<_Hovered> {
  var _hovered = false;

  @override
  Widget build(BuildContext context) => MouseRegion(
    onEnter: (_) => setState(() => _hovered = true),
    onExit: (_) => setState(() => _hovered = false),
    child: GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: widget.onTap,
      child: Container(
        height: widget.height,
        padding: widget.alignment == Alignment.center
            ? null
            : const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
        alignment: widget.alignment,
        decoration: roundedBox(
          widget.color ?? (_hovered ? context.ws.hover : null),
        ),
        child: widget.child,
      ),
    ),
  );
}
