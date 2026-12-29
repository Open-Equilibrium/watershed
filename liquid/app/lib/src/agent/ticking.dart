import 'dart:async';

import 'package:flutter/widgets.dart';

import '../format.dart';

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

class _TickingState() extends State<Ticking> {
  Timer? _tick;
  var _shown = true;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _shown = Visibility.of(context);
    _sync();
  }

  @override
  void didUpdateWidget(Ticking old) {
    super.didUpdateWidget(old);
    if (widget.active != old.active || widget.since != old.since) _sync();
  }

  @override
  void dispose() {
    _tick?.cancel();
    super.dispose();
  }

  void _sync() {
    _tick?.cancel();
    if (widget.active && _shown) _tick = Timer(_untilChange(), _change);
  }

  void _change() {
    setState(() {});
    _sync();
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
  Widget build(BuildContext context) => widget.builder(context);
}
