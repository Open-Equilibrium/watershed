import 'package:flutter/material.dart';

import '../text.dart' show OwnsText;
import '../theme/theme.dart';
import 'host_settings_pane.dart' show SettingRow;

class const NumberField({
  super.key,
  required final int value,
  final int min = 0,
  required final int max,
  required final ValueChanged<int> onCommit,
}) extends StatefulWidget {
  @override
  State<NumberField> createState() => _NumberFieldState();
}

class _NumberFieldState() extends State<NumberField> with OwnsText {
  @override
  late final input = TextEditingController(text: '${widget.value}');
  String? _problem;

  @override
  void didUpdateWidget(NumberField oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.value != widget.value) input.text = '${widget.value}';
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
    crossAxisAlignment: .end,
    children: [
      SizedBox(
        width: 72,
        child: SettingRow.named(
          context,
          TextField(
            controller: input,
            keyboardType: .number,
            textAlign: .end,
            onSubmitted: _commit,
          ),
        ),
      ),
      if (_problem case final problem?)
        Text(problem, style: smallStyle(context.ws.danger)),
    ],
  );
}
