import 'package:flutter/material.dart';

import '../theme/theme.dart';

class NumberField extends StatefulWidget {
  const NumberField({
    super.key,
    required this.value,
    this.min = 0,
    required this.max,
    required this.onCommit,
  });

  final int value;
  final int min;
  final int max;
  final ValueChanged<int> onCommit;

  @override
  State<NumberField> createState() => _NumberFieldState();
}

class _NumberFieldState extends State<NumberField> {
  late final _text = TextEditingController(text: '${widget.value}');
  String? _problem;

  @override
  void didUpdateWidget(NumberField oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.value != widget.value) _text.text = '${widget.value}';
  }

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  void _commit(String text) {
    final NumberField(:min, :max) = widget;
    final value = int.tryParse(text.trim());
    if (value == null || value < min || value > max) {
      setState(() => _problem = 'Enter a number from $min to $max');
      return;
    }
    setState(() => _problem = null);
    widget.onCommit(value);
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.end,
    children: [
      SizedBox(
        width: 72,
        child: TextField(
          controller: _text,
          keyboardType: TextInputType.number,
          textAlign: TextAlign.end,
          onSubmitted: _commit,
        ),
      ),
      if (_problem case final problem?)
        Text(problem, style: smallStyle(context.ws.danger)),
    ],
  );
}
