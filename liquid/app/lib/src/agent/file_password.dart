import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'secret_box.dart';

class const FilePassword({
  super.key,
  required final bool incorrect,
  required final ValueChanged<String> onUnlock,
}) extends StatefulWidget {
  @override
  State<FilePassword> createState() => _FilePasswordState();
}

class _FilePasswordState() extends State<FilePassword> {
  final _input = SecretInput();

  @override
  void initState() {
    super.initState();
    if (widget.incorrect) _input.focus.requestFocus();
  }

  @override
  void dispose() {
    _input.dispose();
    super.dispose();
  }

  void _unlock() {
    final password = _input.controller.text;
    if (password.isEmpty) return;
    _input.forget();
    widget.onUnlock(password);
  }

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const .all(WsMetrics.space4),
      child: Column(
        mainAxisSize: .min,
        spacing: WsMetrics.space3,
        children: [
          Text(
            widget.incorrect
                ? 'Incorrect password. Try again.'
                : 'This file requires a password.',
            style: uiStyle(context.ws.text),
          ),
          ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 320),
            child: Row(
              spacing: WsMetrics.space2,
              children: [
                Expanded(
                  child: SecretBox(
                    _input,
                    label: 'File password',
                    onSubmitted: (_) => _unlock(),
                  ),
                ),
                PrimaryButton(label: 'Unlock', onPressed: _unlock),
              ],
            ),
          ),
        ],
      ),
    ),
  );
}
