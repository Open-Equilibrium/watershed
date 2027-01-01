import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'controls.dart';
import 'theme/icons.dart';
import 'theme/theme.dart';

Future<bool> copies(
  Future<void> written, {
  required ValueChanged<String>? onError,
}) async {
  try {
    await written;
    return true;
  } on Object catch (error) {
    final why = error is PlatformException ? error.message : null;
    onError?.call('Could not copy: ${why ?? error}');
    return false;
  }
}

mixin Copied<T extends StatefulWidget> on State<T> {
  Timer? _shown;

  bool get copied => _shown?.isActive ?? false;

  Future<void> copying(
    Future<void> written, {
    required ValueChanged<String>? onError,
  }) async {
    if (!await copies(written, onError: onError) || !mounted) return;
    _shown?.cancel();
    setState(
      () => _shown = Timer(const Duration(milliseconds: 1200), () {
        if (mounted) setState(() {});
      }),
    );
  }

  @override
  void dispose() {
    _shown?.cancel();
    super.dispose();
  }
}

class const CopyButton({
  super.key,
  required final String label,
  required final Future<void> Function() copy,
  required final ValueChanged<String>? onError,
}) extends StatefulWidget {
  @override
  State<CopyButton> createState() => _CopyButtonState();
}

class _CopyButtonState() extends State<CopyButton> with Copied {
  @override
  Widget build(BuildContext context) => LiquidIconButton(
    icon: copied ? LucideIcons.check : LucideIcons.copy,
    tooltip: copied ? 'Copied' : widget.label,
    onPressed: () => unawaited(copying(widget.copy(), onError: widget.onError)),
  );
}

class const CommandLine(final String command, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Row(
    children: [
      Flexible(child: SelectableText(command, style: monoStyle(context))),
      LiquidIconButton(
        icon: LucideIcons.copy,
        tooltip: 'Copy command',
        semanticsLabel: 'Copy $command',
        onPressed: () =>
            unawaited(Clipboard.setData(ClipboardData(text: command))),
      ),
    ],
  );
}
