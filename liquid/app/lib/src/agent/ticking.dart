import 'dart:async';

import 'package:flutter/widgets.dart';

import '../format.dart';
import '../while_shown.dart';

class const Ticking({
  super.key,
  required final WidgetBuilder builder,
  final bool active = true,
  final Duration every = const Duration(seconds: 1),
  final int? since,
  final DateTime Function() clock = DateTime.now,
}) extends StatefulWidget {
  @override
  State<Ticking> createState() => _TickingState();
}

class _TickingState() extends State<Ticking> with OnScreen<Ticking> {
  Timer? _tick;
  var _stale = false;

  @override
  void showing(bool shown) {
    if (shown && _stale) setState(() {});
    _stale = !shown;
    _tick?.cancel();
    _tick = shown ? Timer(_untilChange(), _change) : null;
  }

  @override
  void didUpdateWidget(Ticking old) {
    super.didUpdateWidget(old);
    if (_tick != null && widget.since != old.since) showing(true);
  }

  void _change() {
    setState(() {});
    showing(true);
  }

  Duration _untilChange() {
    final now = widget.clock().millisecondsSinceEpoch;
    final change = switch (widget.since) {
      null => now + 1,
      final since => now + untilWorkingDurationChanges(now - since),
    };
    final every = widget.every.inMilliseconds;
    return Duration(milliseconds: (change / every).ceil() * every - now);
  }

  @override
  Widget build(BuildContext context) {
    watch(widget.active);
    return widget.builder(context);
  }
}
