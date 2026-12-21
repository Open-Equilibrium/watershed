import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../menu.dart';
import 'css_box.dart';
import 'css_fonts.dart';
import 'css_input.dart';
import 'css_value.dart';

class CssField extends StatelessWidget {
  const CssField({
    super.key,
    required this.box,
    required this.input,
    required this.fonts,
  });

  final Box box;
  final CssInput input;
  final CssFonts fonts;

  @override
  Widget build(BuildContext context) {
    if (box.tag == 'select') return _select();
    return switch (box.props['type']) {
      'checkbox' || 'radio' => _Tick(box: box, input: input),
      'range' => _Range(box: box, input: input),
      _ => _Text(box: box, input: input, fonts: fonts),
    };
  }

  Widget _select() {
    final options = <(String, String)>[
      for (final raw in (box.kit!['children']! as List).whereType<Json>())
        () {
          final label = (raw['children']! as List).join();
          return ('${(raw['props']! as Json)['value'] ?? label}', label);
        }(),
    ];
    final value = '${box.props['value'] ?? options.firstOrNull?.$1 ?? ''}';
    final shown = options.where((option) => option.$1 == value).firstOrNull?.$2;
    final style = box.style.text(fonts);
    return MenuButton<String>(
      width: 200,
      enabled: !box.disabled,
      entries: (choose) => [
        for (final (option, label) in options)
          MenuRow(
            label: label,
            checked: option == value,
            onTap: () => choose(option),
          ),
      ],
      onSelected: (choice) => input.changed(box, choice),
      trigger: (open) {
        input.openers[box.token] = open;
        return Semantics(
          container: true,
          button: true,
          enabled: open != null,
          label: box.word('aria-label'),
          child: Focus(
            focusNode: input.focusOf(box),
            canRequestFocus: open != null,
            onFocusChange: (on) => input.focused(box, on: on),
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: open,
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Flexible(
                    child: Text(
                      shown ?? value,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: style,
                    ),
                  ),
                  Text('  ▾', style: style),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}

class _Text extends StatefulWidget {
  const _Text({required this.box, required this.input, required this.fonts});

  final Box box;
  final CssInput input;
  final CssFonts fonts;

  @override
  State<_Text> createState() => _TextState();
}

class _TextState extends State<_Text> implements CssTextControl {
  late final _text = TextEditingController(text: _value);
  late final _focus = widget.input.focusOf(widget.box);
  int _sent = 0;

  CssInput get _input => widget.input;

  String get _value {
    final props = _input.now(widget.box).props;
    return '${props['value'] ?? props['defaultValue'] ?? ''}';
  }

  @override
  void initState() {
    super.initState();
    _input.texts[widget.box.token] = this;
    _input.events.answered.addListener(_follow);
    _focus.addListener(_focused);
  }

  void _focused() => _input.focused(widget.box, on: _focus.hasFocus);

  void _follow() {
    final value = _value;
    if (_input.events.answered.value < _sent ||
        _input.now(widget.box).props['value'] == null ||
        _text.text == value) {
      return;
    }
    final after = _text.text.length - math.max<int>(0, _text.selection.end);
    _text.value = TextEditingValue(
      text: value,
      selection: TextSelection.collapsed(
        offset: math.max(0, value.length - after),
      ),
    );
  }

  void _changed(String value) => _sent = _input.changed(widget.box, value);

  @override
  bool get composing => _text.value.isComposingRangeValid;

  @override
  void act(String key, {required bool shift}) {
    if (!mounted) return;
    final held = _text.selection;
    switch (key) {
      case 'Enter' when widget.box.tag == 'textarea':
        final from = held.isValid ? held.start : _text.text.length;
        final to = held.isValid ? held.end : from;
        _text.value = TextEditingValue(
          text: _text.text.replaceRange(from, to, '\n'),
          selection: TextSelection.collapsed(offset: from + 1),
        );
        _changed(_text.text);
      case 'Enter':
        _input.submitted(widget.box);
      case 'Tab':
        _input.leave(widget.box, back: shift);
      case 'Escape':
        Actions.maybeInvoke(context, const DismissIntent());
      case 'ArrowUp' || 'ArrowDown':
        final to = key == 'ArrowUp' ? 0 : _text.text.length;
        _text.selection = TextSelection(
          baseOffset: shift ? math.max(0, held.baseOffset) : to,
          extentOffset: to,
        );
    }
  }

  @override
  void didUpdateWidget(_Text old) {
    super.didUpdateWidget(old);
    _follow();
  }

  @override
  void dispose() {
    if (_input.texts[widget.box.token] == this) {
      _input.texts.remove(widget.box.token);
    }
    _input.events.answered.removeListener(_follow);
    _focus.removeListener(_focused);
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final box = widget.box;
    final fonts = widget.fonts;
    final long = box.tag == 'textarea';
    final field = TextField(
      controller: _text,
      focusNode: _focus,
      enabled: !box.disabled,
      obscureText: box.props['type'] == 'password',
      maxLines: long ? null : 1,
      expands: long && box.size.height > 0,
      textAlign: switch (box.style.str('text-align')) {
        'center' => TextAlign.center,
        'right' || 'end' => TextAlign.right,
        _ => TextAlign.left,
      },
      style: box.style.text(fonts),
      cursorColor: colourOf(box.style.map['caret-color']) ?? box.style.colour,
      inputFormatters: [
        if (box.props['type'] == 'number')
          FilteringTextInputFormatter.allow(RegExp('[-0-9.,eE]')),
      ],
      decoration: InputDecoration.collapsed(
        hintText: box.word('placeholder'),
        hintStyle: box.placeholder?.text(fonts),
      ),
      onChanged: _changed,
      onEditingComplete: long ? null : _text.clearComposing,
      onSubmitted: long ? null : (_) => _input.submitted(box),
    );
    final label = box.word('aria-label');
    return label != null ? Semantics(label: label, child: field) : field;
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
    final accent = colourOf(box.style.map['accent-color']);
    return Semantics(
      checked: on,
      inMutuallyExclusiveGroup: round,
      label: box.word('aria-label'),
      onTap: box.disabled ? null : () => input.toggle(box),
      child: Focus(
        focusNode: input.focusOf(box),
        onFocusChange: (on) => input.focused(box, on: on),
        child: SizedBox.square(
          dimension: 16,
          child: CustomPaint(
            painter: _TickPainter(
              on: on,
              round: round,
              accent: accent ?? const Color(0xff2563eb),
              line: box.style.colour.withValues(alpha: 0.5),
            ),
          ),
        ),
      ),
    );
  }
}

class _TickPainter extends CustomPainter {
  const _TickPainter({
    required this.on,
    required this.round,
    required this.accent,
    required this.line,
  });

  final bool on;
  final bool round;
  final Color accent;
  final Color line;

  @override
  void paint(Canvas canvas, Size size) {
    final rect = (Offset.zero & size).deflate(0.75);
    final radius = Radius.circular(round ? size.width : size.width * 0.25);
    final shape = RRect.fromRectAndRadius(rect, radius);
    if (!on) {
      canvas.drawRRect(
        shape,
        Paint()
          ..color = line
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1.5,
      );
      return;
    }
    canvas.drawRRect(shape, Paint()..color = accent);
    final light = Paint()..color = const Color(0xffffffff);
    if (round) {
      canvas.drawCircle(size.center(Offset.zero), size.width * 0.18, light);
      return;
    }
    canvas.drawPath(
      Path()
        ..moveTo(size.width * 0.27, size.height * 0.52)
        ..lineTo(size.width * 0.44, size.height * 0.68)
        ..lineTo(size.width * 0.74, size.height * 0.34),
      light
        ..style = PaintingStyle.stroke
        ..strokeWidth = size.width * 0.12,
    );
  }

  @override
  bool shouldRepaint(_TickPainter old) =>
      old.on != on ||
      old.round != round ||
      old.accent != accent ||
      old.line != line;
}

class _Range extends StatelessWidget {
  const _Range({required this.box, required this.input});

  final Box box;
  final CssInput input;

  @override
  Widget build(BuildContext context) {
    final least = number(box.props['min']);
    final most = number(box.props['max'], 100);
    final step = number(box.props['step'], 1);
    final accent =
        colourOf(box.style.map['accent-color']) ?? const Color(0xff2563eb);
    String text(double value) =>
        value == value.roundToDouble() ? '${value.round()}' : '$value';
    return SliderTheme(
      data: SliderThemeData(
        trackHeight: 4,
        activeTrackColor: accent,
        inactiveTrackColor: box.style.colour.withValues(alpha: 0.2),
        thumbColor: accent,
        overlayShape: SliderComponentShape.noOverlay,
        thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 7),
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
