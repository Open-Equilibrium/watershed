import 'dart:async';

import 'package:flutter/widgets.dart';

class Ticking extends StatefulWidget {
  const Ticking({
    super.key,
    required this.builder,
    this.active = true,
    this.every = const Duration(seconds: 1),
  });

  final WidgetBuilder builder;
  final bool active;
  final Duration every;

  @override
  State<Ticking> createState() => _TickingState();
}

class _TickingState extends State<Ticking> {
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
