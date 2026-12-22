import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/tokens.g.dart';

const stopPendingLimit = Duration(seconds: 10);
const stopLandedGuard = Duration(milliseconds: 500);

enum _Stop { pending, timedOut, landed }

class PrimaryAction extends StatefulWidget {
  const PrimaryAction({
    super.key,
    required this.thread,
    required this.running,
    required this.turn,
    required this.sendable,
    required this.editing,
    required this.sending,
    required this.steerFirst,
    required this.blocked,
    this.compacts,
    required this.onSend,
    required this.onStop,
  });

  final Object thread;
  final bool running;
  final int? turn;
  final bool sendable;
  final bool editing;
  final bool sending;
  final bool steerFirst;
  final String blocked;
  final String? compacts;
  final void Function({required bool steer}) onSend;
  final VoidCallback onStop;

  @override
  State<PrimaryAction> createState() => PrimaryActionState();
}

class PrimaryActionState extends State<PrimaryAction> {
  static bool get _onMac => defaultTargetPlatform == TargetPlatform.macOS;

  _Stop? _stop;
  var _clicked = false;
  Timer? _timer;
  var _alternate = false;

  bool get _stopping => _stop == _Stop.pending || _stop == _Stop.timedOut;

  @override
  void initState() {
    super.initState();
    HardwareKeyboard.instance.addHandler(_watch);
  }

  @override
  void didUpdateWidget(PrimaryAction oldWidget) {
    super.didUpdateWidget(oldWidget);
    final next =
        widget.turn != null &&
        oldWidget.turn != null &&
        widget.turn != oldWidget.turn;
    if (next) {
      _enter(null);
    } else if (_stopping && !widget.running) {
      _enter(_clicked ? _Stop.landed : null);
    } else if (_stop == _Stop.landed && widget.running) {
      _enter(null);
    }
  }

  @override
  void dispose() {
    HardwareKeyboard.instance.removeHandler(_watch);
    _timer?.cancel();
    super.dispose();
  }

  bool _watch(KeyEvent _) {
    final keyboard = HardwareKeyboard.instance;
    final held = _onMac ? keyboard.isMetaPressed : keyboard.isControlPressed;
    if (held != _alternate) setState(() => _alternate = held);
    return false;
  }

  void _enter(_Stop? phase) {
    _timer?.cancel();
    _stop = phase;
    _timer = switch (phase) {
      _Stop.pending => Timer(
        stopPendingLimit,
        () => setState(() => _enter(_Stop.timedOut)),
      ),
      _Stop.landed => Timer(
        stopLandedGuard,
        () => setState(() => _enter(null)),
      ),
      _ => null,
    };
  }

  void requestStop({bool clicked = false}) {
    if (_stop == _Stop.pending) return;
    setState(() {
      _clicked = clicked;
      _enter(_Stop.pending);
    });
    widget.onStop();
  }

  void _send() {
    if (_stop == _Stop.landed) return;
    widget.onSend(steer: widget.running && widget.steerFirst != _alternate);
  }

  @override
  Widget build(BuildContext context) {
    final keys = Keymap.of(context);
    final stop = StopButton(
      shortcut: keys.label(Command.stop),
      onPressed: _stop == _Stop.pending
          ? null
          : () => requestStop(clicked: true),
    );
    if ((widget.running || _stopping) && !widget.sendable && !widget.editing) {
      return stop;
    }
    final dispatches = widget.running && !widget.editing;
    final steers = widget.steerFirst != _alternate;
    final other = [
      '${_onMac ? '⌘' : 'Ctrl'}-click',
      if (keys.label(Command.queue) case final label when label.isNotEmpty)
        label,
    ].join(' or ');
    final send = SendButton(
      label: widget.editing
          ? 'Update queued message'
          : !dispatches
          ? widget.compacts == null
                ? 'Submit message'
                : 'Compact and send'
          : steers
          ? 'Steer message'
          : 'Queue message',
      icon: widget.editing
          ? LucideIcons.check
          : !dispatches
          ? LucideIcons.arrowUp
          : steers
          ? LucideIcons.cornerUpRight
          : LucideIcons.listPlus,
      tooltip: widget.editing
          ? null
          : !dispatches
          ? widget.compacts
          : widget.steerFirst
          ? 'Click to steer, $other to queue'
          : 'Click to queue, $other to steer',
      busy: widget.sending,
      shortcut: keys.label(
        dispatches && _alternate ? Command.queue : Command.send,
      ),
      onPressed: widget.sendable && !widget.sending ? _send : null,
      disabledReason: widget.blocked,
    );
    return _stopping
        ? Row(
            mainAxisSize: MainAxisSize.min,
            spacing: WsMetrics.space3,
            children: [send, stop],
          )
        : send;
  }
}
