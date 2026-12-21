import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../../controls.dart';
import '../../menu.dart';
import '../../shortcuts/keymap.dart';
import '../../text.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import '../cell_pickers.dart';
import '../table_cells.dart';
import 'css_box.dart';
import 'css_input.dart';
import 'css_kinds.dart';
import 'css_moments.dart';
import 'css_value.dart';

class CssPicker extends StatefulWidget {
  const CssPicker({
    super.key,
    required this.box,
    required this.input,
    required this.child,
  });

  final Box box;
  final CssInput input;
  final Widget child;

  static bool fits(Box box) => box.isMoment || box.kind == 'color';

  @override
  State<CssPicker> createState() => _CssPickerState();
}

class _CssPickerState extends State<CssPicker> {
  final _shown = OverlayPortalController();
  final _typed = TextEditingController();

  CssInput get _input => widget.input;

  Box get _box => _input.now(widget.box);

  String get _value => '${_box.props['value'] ?? ''}';

  @override
  void initState() {
    super.initState();
    _input.openers[widget.box.token] = _open;
  }

  @override
  void didUpdateWidget(CssPicker old) {
    super.didUpdateWidget(old);
    _input.openers[widget.box.token] = _open;
  }

  @override
  void dispose() {
    _typed.dispose();
    super.dispose();
  }

  String get _locale =>
      intlLocale(Localizations.localeOf(context), DateFormat.localeExists);

  void _open() {
    if (_box.disabled || _box.props['readOnly'] == true) return;
    if (_shown.isShowing) return _close();
    final day = dayOf(_box.kind, _value);
    writeText(
      _typed,
      TextEditingValue(
        text: _box.kind == 'color'
            ? _value
            : day == null
            ? ''
            : shownDays(_locale).format(day),
      ),
    );
    _shown.show();
  }

  void _close() {
    _shown.hide();
    _input.focusOf(_box).requestFocus();
  }

  void _give(String value) {
    _input.changed(_box, {'value': value});
    _close();
  }

  void _day(DateTime day) => _give(dayIn(_box.kind, day, _value));

  Widget _menu(BuildContext context) {
    final box = _box;
    return switch (box.kind) {
      'color' => _Colours(text: _typed, value: _value, onColour: _give),
      'time' => Menu(
        width: 140,
        fromChecked: true,
        entries: [
          for (final time in timesOf(box))
            MenuRow(
              label: _spoken(time),
              checked: _value.startsWith(time),
              onTap: () => _give(time),
            ),
        ],
      ),
      'month' => Menu(
        width: 180,
        fromChecked: true,
        entries: [
          for (final month in _months())
            MenuRow(
              label: DateFormat.yMMMM('en_US').format(month),
              checked: _value == dayIn('month', month, ''),
              onTap: () => _give(dayIn('month', month, '')),
            ),
        ],
      ),
      _ => DatePicker(
        text: _typed,
        locale: _locale,
        onDay: _day,
        onEnter: () {
          final day = parseDay(_typed.text, _locale);
          day == null ? _close() : _day(day);
        },
        onClear: () => _give(''),
        onClose: _close,
        onTab: (_) => _close(),
      ),
    };
  }

  Iterable<DateTime> _months() {
    final year = (dayOf('month', _value) ?? DateTime.now()).year;
    return [for (var month = 1; month <= 12; month++) DateTime(year, month)];
  }

  String _spoken(String time) {
    final [hour, minute] = time.split(':').map(int.parse).toList();
    return DateFormat.jm('en_US').format(DateTime(2000, 1, 1, hour, minute));
  }

  double get _height => switch (_box.kind) {
    'color' => _Colours.height,
    'time' || 'month' => 320,
    _ => DatePicker.height,
  };

  @override
  Widget build(BuildContext context) => AnchoredMenu(
    controller: _shown,
    height: _height,
    onTapOutside: (_) => _shown.hide(),
    menu: (context) => CallbackShortcuts(
      bindings: {const Keys(LogicalKeyboardKey.escape).activator: _close},
      child: _menu(context),
    ),
    child: widget.child,
  );
}

class _Colours extends StatelessWidget {
  const _Colours({
    required this.text,
    required this.value,
    required this.onColour,
  });

  final TextEditingController text;
  final String value;
  final ValueChanged<String> onColour;

  static const _side = 22.0;
  static const _across = 9;
  static const height = 5 * (_side + 4) + 30 + 3 * WsMetrics.space2;

  static final _all = [
    for (var step = 0; step < _across; step++)
      Color.lerp(
        const Color(0xff000000),
        const Color(0xffffffff),
        step / (_across - 1),
      )!,
    for (final light in const [0.8, 0.65, 0.5, 0.35])
      for (var step = 0; step < _across; step++)
        HSLColor.fromAHSL(1, step * 360 / _across, 0.85, light).toColor(),
  ];

  static String _hex(Color colour) => hexOf(colour).substring(0, 7);

  void _named(String typed) {
    final digits = typed.trim().replaceFirst('#', '').toLowerCase();
    final sound = RegExp(r'^[0-9a-f]{6}$').hasMatch(digits);
    onColour(sound ? '#$digits' : value);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return FloatingPanel(
      width: _across * (_side + 4) + 2 * WsMetrics.space2,
      padding: const EdgeInsets.all(WsMetrics.space2),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space2,
        children: [
          Wrap(
            children: [
              for (final (index, colour) in _all.indexed)
                Semantics(
                  button: true,
                  label: _hex(colour),
                  child: InkWell(
                    autofocus: _hex(colour) == value || index == 0,
                    onTap: () => onColour(_hex(colour)),
                    child: Container(
                      width: _side,
                      height: _side,
                      margin: const EdgeInsets.all(2),
                      decoration: BoxDecoration(
                        color: colour,
                        borderRadius: BorderRadius.circular(WsMetrics.radius),
                        border: Border.all(
                          color: _hex(colour) == value ? ws.text : ws.border,
                          width: _hex(colour) == value ? 2 : 1,
                        ),
                      ),
                    ),
                  ),
                ),
            ],
          ),
          SizedBox(
            height: 30,
            child: TextField(
              controller: text,
              style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
              decoration: const InputDecoration(isDense: true),
              onSubmitted: _named,
            ),
          ),
        ],
      ),
    );
  }
}
