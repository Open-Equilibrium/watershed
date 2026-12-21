import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../menu.dart';
import 'css_box.dart';
import 'css_control.dart';
import 'css_input.dart';
import 'css_shape.dart';
import 'css_value.dart';

class CssField extends StatelessWidget {
  const CssField({
    super.key,
    required this.box,
    required this.input,
    required this.shaper,
  });

  final Box box;
  final CssInput input;
  final TextShaper shaper;

  @override
  Widget build(BuildContext context) {
    if (box.tag == 'select') return _select();
    return switch (box.props['type']) {
      'checkbox' || 'radio' => _Tick(box: box, input: input),
      'range' => _Range(box: box, input: input),
      _ => _Text(box: box, input: input, shaper: shaper),
    };
  }

  Widget _select() {
    final chosen = chosenOf(box);
    return Semantics(
      value: labelOfChoice(box),
      child: MenuButton<String>(
        width: 200,
        enabled: !box.disabled,
        semanticsLabel: box.word('aria-label'),
        entries: (choose) => [
          for (final (option, label) in optionsOf(box))
            MenuRow(
              label: label,
              checked: option == chosen,
              onTap: () => choose(option),
            ),
        ],
        onSelected: (choice) => input.changed(box, choice),
        child: const SizedBox.expand(),
      ),
    );
  }
}

class _Text extends StatefulWidget {
  const _Text({required this.box, required this.input, required this.shaper});

  final Box box;
  final CssInput input;
  final TextShaper shaper;

  @override
  State<_Text> createState() => _TextState();
}

class _TextState extends State<_Text> {
  late final _text = TextEditingController(text: _value);
  late final _focus = widget.input.focusOf(widget.box);
  String? _sent;

  String get _value =>
      '${widget.box.props['value'] ?? widget.box.props['defaultValue'] ?? ''}';

  @override
  void initState() {
    super.initState();
    _focus.addListener(_focused);
  }

  void _focused() => widget.input.focused(widget.box, on: _focus.hasFocus);

  @override
  void didUpdateWidget(_Text old) {
    super.didUpdateWidget(old);
    if (_value == _sent) _sent = null;
    if (_sent == null &&
        widget.box.props['value'] != null &&
        _text.text != _value) {
      _text.value = TextEditingValue(
        text: _value,
        selection: TextSelection.collapsed(offset: _value.length),
      );
    }
  }

  @override
  void dispose() {
    _focus.removeListener(_focused);
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final box = widget.box;
    final long = box.tag == 'textarea';
    final (:style, :hint, :down) = _dressed(long: long);
    final field = TextField(
      controller: _text,
      focusNode: _focus,
      enabled: !box.disabled,
      obscureText: box.props['type'] == 'password',
      maxLines: long ? null : 1,
      expands: long && box.size.height > 0,
      textAlignVertical: long ? TextAlignVertical.top : null,
      textAlign: switch (box.style.str('text-align')) {
        'center' => TextAlign.center,
        'right' || 'end' => TextAlign.right,
        _ => TextAlign.left,
      },
      style: style,
      cursorColor: colourOf(box.style.map['caret-color']) ?? box.style.colour,
      inputFormatters: [
        if (box.props['type'] == 'number')
          FilteringTextInputFormatter.allow(RegExp('[-0-9.,eE]')),
      ],
      decoration: InputDecoration.collapsed(
        hintText: box.word('placeholder'),
        hintStyle: hint,
      ),
      onChanged: (value) {
        _sent = value;
        widget.input.changed(box, value);
      },
      onSubmitted: long ? null : (_) => widget.input.submitted(box),
    );
    final label = box.word('aria-label');
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: (_, event) => widget.input.key(box, event),
      child: Transform.translate(
        offset: Offset(0, down),
        child: Align(
          alignment: long ? Alignment.topLeft : Alignment.centerLeft,
          child: label != null ? Semantics(label: label, child: field) : field,
        ),
      ),
    );
  }

  ({TextStyle style, TextStyle? hint, double down}) _dressed({
    required bool long,
  }) {
    final (box, shaper) = (widget.box, widget.shaper);
    final strut = shaper.strut(box.style);
    final tall = long
        ? shaper.lineHeight(box.style)
        : textHeight(box.style, shaper);
    final own = strut.paragraph.height;
    final height = long ? tall / box.style.fontSize : null;
    final fonts = shaper.ink.fonts;
    return (
      style: box.style.text(fonts, height: height),
      hint: box.placeholder?.text(fonts, height: height),
      down: textBaseline(tall, strut) - tall / 2 - (strut.baseline - own / 2),
    );
  }
}

class _Tick extends StatelessWidget {
  const _Tick({required this.box, required this.input});

  final Box box;
  final CssInput input;

  @override
  Widget build(BuildContext context) {
    final round = box.props['type'] == 'radio';
    final on = box.props['checked'] == true;
    void toggle() => input.toggle(box);
    return Semantics(
      checked: on,
      inMutuallyExclusiveGroup: round,
      label: box.word('aria-label'),
      onTap: box.disabled ? null : toggle,
      child: Focus(
        focusNode: input.focusOf(box),
        onFocusChange: (on) => input.focused(box, on: on),
        onKeyEvent: (_, event) {
          final space = event.logicalKey == LogicalKeyboardKey.space;
          if (event is! KeyDownEvent || !space) return KeyEventResult.ignored;
          toggle();
          return KeyEventResult.handled;
        },
        child: GestureDetector(
          onTap: box.disabled ? null : toggle,
          child: const SizedBox.expand(),
        ),
      ),
    );
  }
}

const _unseen = Color(0x00000000);

class _Range extends StatelessWidget {
  const _Range({required this.box, required this.input});

  final Box box;
  final CssInput input;

  @override
  Widget build(BuildContext context) {
    final least = number(box.props['min']);
    final most = number(box.props['max'], 100);
    final step = number(box.props['step'], 1);
    String text(double value) =>
        value == value.roundToDouble() ? '${value.round()}' : '$value';
    return SliderTheme(
      data: const SliderThemeData(
        trackHeight: 8,
        activeTrackColor: _unseen,
        inactiveTrackColor: _unseen,
        disabledActiveTrackColor: _unseen,
        disabledInactiveTrackColor: _unseen,
        activeTickMarkColor: _unseen,
        inactiveTickMarkColor: _unseen,
        thumbColor: _unseen,
        disabledThumbColor: _unseen,
        overlayShape: RoundSliderOverlayShape(overlayRadius: 0),
        thumbShape: RoundSliderThumbShape(
          enabledThumbRadius: 8,
          elevation: 0,
          pressedElevation: 0,
        ),
      ),
      child: Slider(
        focusNode: input.focusOf(box),
        min: least,
        max: most > least ? most : least + 1,
        value: number(
          box.props['value'],
          least,
        ).clamp(least, most > least ? most : least + 1),
        divisions: step > 0 && (most - least) / step < 1000
            ? ((most - least) / step).round().clamp(1, 1000)
            : null,
        semanticFormatterCallback: text,
        onChanged: box.disabled
            ? null
            : (value) => input.changed(box, text(value)),
      ),
    );
  }
}
