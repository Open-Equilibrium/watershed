import 'dart:async';

import 'package:flutter/widgets.dart';

class const Ticking({
  super.key,
  required final WidgetBuilder builder,
  final bool active = true,
  final Duration every = const Duration(seconds: 1),
}) extends StatefulWidget {
  @override
  State<Ticking> createState() => _TickingState();
}

class _TickingState() extends State<Ticking> {
  Timer? _tick;

  @override
  void initState() {
    super.initState();
    _sync();
  }

  @override
  void didUpdateWidget(Ticking old) {
    super.didUpdateWidget(old);
    if (widget.active != old.active) _sync();
  }

  @override
  void dispose() {
    _tick?.cancel();
    super.dispose();
  }

  void _sync() {
    _tick?.cancel();
    if (widget.active) {
      _tick = Timer.periodic(widget.every, (_) => setState(() {}));
    }
  }

  @override
  Widget build(BuildContext context) => widget.builder(context);
}
