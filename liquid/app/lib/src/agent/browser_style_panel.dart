import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'key_pastes.dart';

typedef BrowserStyleEdit = void Function(String property, String value);

const _labelWidth = 82.0;
const _fonts = ['inherit', 'system-ui', 'sans-serif', 'serif', 'monospace'];
const _weights = ['300', '400', '500', '600', '700', '800', '900'];

class BrowserStylePanel extends StatefulWidget {
  const BrowserStylePanel({
    super.key,
    required this.style,
    required this.size,
    required this.onEdit,
  });

  final Map<String, String> style;
  final Size size;
  final BrowserStyleEdit onEdit;

  @override
  State<BrowserStylePanel> createState() => _BrowserStylePanelState();
}

class _BrowserStylePanelState extends State<BrowserStylePanel> {
  late final Map<String, TextEditingController> _fields;
  late String _font;
  late String _weight;
  late double _opacity;
  var _locked = true;

  double get _ratio =>
      widget.size.height > 0 ? widget.size.width / widget.size.height : 1;

  @override
  void initState() {
    super.initState();
    final style = widget.style;
    String px(String property) =>
        '${(double.tryParse(style[property]?.replaceAll('px', '') ?? '') ?? 0).round()}';
    _fields = {
      'font-size': TextEditingController(text: px('font-size')),
      'line-height': TextEditingController(text: style['line-height'] ?? ''),
      'color': TextEditingController(text: style['color'] ?? ''),
      'background-color': TextEditingController(
        text: style['background-color'] ?? '',
      ),
      'border-radius': TextEditingController(text: px('border-radius')),
      'border-color': TextEditingController(text: style['border-color'] ?? ''),
      'border-width': TextEditingController(text: px('border-width')),
      'width': TextEditingController(text: '${widget.size.width.round()}'),
      'height': TextEditingController(text: '${widget.size.height.round()}'),
      'padding': TextEditingController(text: style['padding'] ?? ''),
      'margin': TextEditingController(text: style['margin'] ?? ''),
      'gap': TextEditingController(
        text: style['gap'] == 'normal' ? '0px' : style['gap'] ?? '',
      ),
    };
    final font = style['font-family'];
    _font = _fonts.contains(font) ? font! : 'inherit';
    final weight = style['font-weight'];
    _weight = _weights.contains(weight) ? weight! : '400';
    _opacity = (double.tryParse(style['opacity'] ?? '') ?? 1).clamp(0, 1);
  }

  @override
  void dispose() {
    for (final field in _fields.values) {
      field.dispose();
    }
    super.dispose();
  }

  void _pixels(String property, String text) {
    if (text.isNotEmpty) widget.onEdit(property, '${text}px');
  }

  void _text(String property, String text) {
    if (text.trim().isNotEmpty) widget.onEdit(property, text.trim());
  }

  void _border(String text) {
    if (text.isEmpty) return;
    widget.onEdit('border-style', 'solid');
    widget.onEdit('border-width', '${text}px');
  }

  void _dimension(String property, String text) {
    final size = double.tryParse(text);
    if (size == null || size <= 0) return;
    widget.onEdit(property, '${size.round()}px');
    if (!_locked || _ratio <= 0) return;
    final width = property == 'width';
    final other = width ? 'height' : 'width';
    final linked = (width ? size / _ratio : size * _ratio).round();
    final value = '${linked < 1 ? 1 : linked}';
    _fields[other]!.text = value;
    widget.onEdit(other, '${value}px');
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    Widget section(List<Widget> rows) => Container(
      padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
      decoration: BoxDecoration(
        border: Border(top: BorderSide(color: ws.border)),
      ),
      child: Column(children: rows),
    );
    return ConstrainedBox(
      key: const Key('browser style panel'),
      constraints: const BoxConstraints(maxHeight: 176),
      child: SingleChildScrollView(
        child: Column(
          children: [
            section([
              _Row(
                label: 'Font',
                child: _Choice(
                  value: _font,
                  values: _fonts,
                  onChanged: (font) {
                    setState(() => _font = font);
                    widget.onEdit('font-family', font);
                  },
                ),
              ),
              _field('Font size', 'font-size', _pixels, unit: 'px'),
              _Row(
                label: 'Font weight',
                child: _Choice(
                  value: _weight,
                  values: _weights,
                  onChanged: (weight) {
                    setState(() => _weight = weight);
                    widget.onEdit('font-weight', weight);
                  },
                ),
              ),
              _field('Line height', 'line-height', _text, hint: 'normal / 1.4'),
            ]),
            section([
              _field('Text color', 'color', _text, swatch: true),
              _field('Background', 'background-color', _text, swatch: true),
              _Row(
                label: 'Opacity',
                child: SizedBox(
                  height: 28,
                  child: Slider(
                    value: _opacity,
                    divisions: 20,
                    onChanged: (opacity) {
                      setState(() => _opacity = opacity);
                      widget.onEdit(
                        'opacity',
                        '${(opacity * 100).round() / 100}',
                      );
                    },
                  ),
                ),
              ),
            ]),
            section([
              _field('Radius', 'border-radius', _pixels, unit: 'px'),
              _field('Border color', 'border-color', _text, swatch: true),
              _field(
                'Border width',
                'border-width',
                (_, text) => _border(text),
                unit: 'px',
              ),
            ]),
            section([
              Row(
                children: [
                  Expanded(
                    child: Column(
                      children: [
                        _field('Width', 'width', _dimension, unit: 'px'),
                        _field('Height', 'height', _dimension, unit: 'px'),
                      ],
                    ),
                  ),
                  LiquidIconButton(
                    icon: _locked ? LucideIcons.link : LucideIcons.unlink2,
                    tooltip: 'Lock aspect ratio',
                    on: _locked,
                    onPressed: () => setState(() => _locked = !_locked),
                  ),
                ],
              ),
              _field('Padding', 'padding', _text, hint: '0 0 0 0'),
              _field('Margin', 'margin', _text, hint: '0 0 0 0'),
              _field('Gap', 'gap', _text, hint: '0px'),
            ]),
          ],
        ),
      ),
    );
  }

  Widget _field(
    String label,
    String property,
    void Function(String property, String text) edit, {
    String? unit,
    String? hint,
    bool swatch = false,
  }) {
    final ws = context.ws;
    final controller = _fields[property]!;
    return _Row(
      label: label,
      child: Row(
        children: [
          if (swatch)
            ListenableBuilder(
              listenable: controller,
              builder: (context, _) => Container(
                width: 16,
                height: 16,
                margin: const EdgeInsets.only(right: WsMetrics.space1),
                decoration: BoxDecoration(
                  color: cssColor(controller.text),
                  border: Border.all(color: ws.border),
                  borderRadius: BorderRadius.circular(4),
                ),
              ),
            ),
          Expanded(
            child: WithoutKeys(
              builder: (keys) => TextField(
                key: Key('browser style $label'),
                controller: controller,
                style: monoStyle(context, color: ws.text),
                contextMenuBuilder: keys.menu,
                inputFormatters: [
                  keys,
                  LengthLimitingTextInputFormatter(200),
                  if (unit != null) FilteringTextInputFormatter.digitsOnly,
                ],
                decoration: InputDecoration(
                  isDense: true,
                  hintText: hint,
                  suffixText: unit,
                  semanticCounterText: '',
                ),
                onChanged: (text) => edit(property, text),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

Color? cssColor(String text) {
  final value = text.trim().toLowerCase();
  final hex = RegExp(r'^#([0-9a-f]{6})$').firstMatch(value);
  if (hex != null) return Color(0xFF000000 | int.parse(hex[1]!, radix: 16));
  final rgb = RegExp(
    r'^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*(?:,\s*([\d.]+)\s*)?\)$',
  ).firstMatch(value);
  if (rgb == null) return null;
  int channel(int group) => int.parse(rgb[group]!).clamp(0, 255);
  final alpha = double.tryParse(rgb[4] ?? '1') ?? 1;
  return Color.fromARGB(
    (alpha.clamp(0, 1) * 255).round(),
    channel(1),
    channel(2),
    channel(3),
  );
}

class _Row extends StatelessWidget {
  const _Row({required this.label, required this.child});

  final String label;
  final Widget child;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 2),
    child: Row(
      children: [
        SizedBox(
          width: _labelWidth,
          child: Text(label, style: smallStyle(context.ws.textMuted)),
        ),
        const SizedBox(width: WsMetrics.space2),
        Expanded(child: child),
      ],
    ),
  );
}

class _Choice extends StatelessWidget {
  const _Choice({
    required this.value,
    required this.values,
    required this.onChanged,
  });

  final String value;
  final List<String> values;
  final ValueChanged<String> onChanged;

  @override
  Widget build(BuildContext context) => DropdownButton<String>(
    value: value,
    isDense: true,
    isExpanded: true,
    underline: const SizedBox.shrink(),
    style: monoStyle(context, color: context.ws.text),
    items: [
      for (final item in values)
        DropdownMenuItem(value: item, child: Text(item)),
    ],
    onChanged: (item) {
      if (item != null) onChanged(item);
    },
  );
}
