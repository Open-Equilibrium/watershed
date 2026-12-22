import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';

const closeConfirmWindow = Duration(seconds: 3);

class ArmedAction extends ValueNotifier<String?> {
  ArmedAction() : super(null);

  Timer? _disarm;
  AppLifecycleListener? _blur;
  String? head;

  bool armed(String action) => value == action;

  void arm(String action, String? headSha) {
    release();
    value = action;
    head = headSha;
    _disarm = Timer(closeConfirmWindow, release);
    _blur = AppLifecycleListener(onInactive: release);
    HardwareKeyboard.instance.addHandler(_escape);
  }

  bool _escape(KeyEvent event) {
    if (event is KeyDownEvent &&
        event.logicalKey == LogicalKeyboardKey.escape) {
      release();
    }
    return false;
  }

  void release() {
    _disarm?.cancel();
    _blur?.dispose();
    _blur = null;
    HardwareKeyboard.instance.removeHandler(_escape);
    value = null;
  }

  @override
  void dispose() {
    _disarm?.cancel();
    _blur?.dispose();
    HardwareKeyboard.instance.removeHandler(_escape);
    super.dispose();
  }
}

class ActionButton extends StatefulWidget {
  const ActionButton({
    super.key,
    required this.label,
    required this.busy,
    required this.run,
    this.confirm,
    this.icon,
    this.color,
    this.tooltip,
    this.head,
    this.disabledReason,
  });

  final String label;
  final String? confirm;
  final String busy;
  final IconData? icon;
  final Color? color;
  final String? tooltip;
  final String? head;
  final String? disabledReason;
  final Future<void> Function(String? head) run;

  @override
  State<ActionButton> createState() => _ActionButtonState();
}

class _ActionButtonState extends State<ActionButton> {
  static const _action = 'action';
  final _armed = ArmedAction();
  bool _busy = false;

  @override
  void dispose() {
    _armed.dispose();
    super.dispose();
  }

  Future<void> _run(String? head) async {
    _armed.release();
    setState(() => _busy = true);
    try {
      await widget.run(head);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _press() {
    if (_busy) return;
    if (widget.confirm == null) {
      unawaited(_run(widget.head));
    } else if (_armed.armed(_action)) {
      unawaited(_run(_armed.head));
    } else {
      _armed.arm(_action, widget.head);
    }
  }

  @override
  Widget build(BuildContext context) => TapRegion(
    onTapOutside: (_) => _armed.release(),
    child: ListenableBuilder(
      listenable: _armed,
      builder: (context, _) {
        final button = SecondaryButton(
          icon: widget.icon,
          color: widget.color,
          label: _busy
              ? widget.busy
              : _armed.armed(_action)
              ? widget.confirm!
              : widget.label,
          onPressed: widget.disabledReason == null ? _press : null,
          disabledReason: widget.disabledReason,
        );
        return switch (widget.tooltip) {
          final tooltip? => Tooltip(message: tooltip, child: button),
          null => button,
        };
      },
    ),
  );
}
