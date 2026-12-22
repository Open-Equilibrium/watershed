import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'controls.dart';
import 'theme/icons.dart';

mixin Copied<T extends StatefulWidget> on State<T> {
  Timer? _shown;

  bool get copied => _shown?.isActive ?? false;

  Future<void> copying(
    Future<void> written, {
    required ValueChanged<String>? onError,
  }) async {
    try {
      await written;
    } on Object catch (error) {
      final why = error is PlatformException ? error.message : null;
      onError?.call('Could not copy: ${why ?? error}');
      return;
    }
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
  const CopyButton({
    super.key,
    required this.label,
    required this.copy,
    required this.onError,
  });

  final String label;
  final Future<void> Function() copy;
  final ValueChanged<String>? onError;

  @override
  State<CopyButton> createState() => _CopyButtonState();
}

class _CopyButtonState extends State<CopyButton> with Copied {
  @override
  Widget build(BuildContext context) => LiquidIconButton(
    icon: copied ? LucideIcons.check : LucideIcons.copy,
    tooltip: copied ? 'Copied' : widget.label,
    onPressed: () => unawaited(copying(widget.copy(), onError: widget.onError)),
  );
}
