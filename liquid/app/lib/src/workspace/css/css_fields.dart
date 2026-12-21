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
    final style = box.style.text(fonts, height: box.style.lineHeight);
    return MenuButton<String>(
      width: 200,
      semanticsLabel: box.word('aria-label'),
      entries: (choose) => [
        for (final (option, label) in options)
          MenuRow(
            label: label,
            checked: option == value,
            onTap: () => choose(option),
          ),
      ],
      onSelected: (choice) => input.changed(box, choice),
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
      style: box.style.text(fonts, height: box.style.lineHeight),
      cursorColor: colourOf(box.style.map['caret-color']) ?? box.style.colour,
      inputFormatters: [
        if (box.props['type'] == 'number')
          FilteringTextInputFormatter.allow(RegExp('[-0-9.,eE]')),
      ],
      decoration: InputDecoration.collapsed(
        hintText: box.word('placeholder'),
        hintStyle: box.placeholder?.text(fonts, height: box.style.lineHeight),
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
      child: label != null ? Semantics(label: label, child: field) : field,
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
    final accent = colourOf(box.style.map['accent-color']);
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
