import 'dart:async';

import 'package:flutter/material.dart';

import 'controls.dart';
import 'theme/icons.dart';

mixin Copied<T extends StatefulWidget> on State<T> {
  Timer? _shown;

  bool get copied => _shown?.isActive ?? false;

  Future<void> copying(Future<void> written) async {
    await written;
    if (!mounted) return;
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

class CopyButton extends StatefulWidget {
  const CopyButton({super.key, required this.label, required this.copy});

  final String label;
  final Future<void> Function() copy;

  @override
  State<CopyButton> createState() => _CopyButtonState();
}

class _CopyButtonState extends State<CopyButton> with Copied {
  @override
  Widget build(BuildContext context) => LiquidIconButton(
    icon: copied ? LucideIcons.check : LucideIcons.copy,
    tooltip: copied ? 'Copied' : widget.label,
    onPressed: () => unawaited(copying(widget.copy())),
  );
}
