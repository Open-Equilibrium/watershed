import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';

const wheelRest = Duration(milliseconds: 250);

class WheelLatch(final ScrollController _page) {
  Object? _owner;
  var _last = Duration.zero;

  bool _take(Object asking, PointerSignalEvent event) {
    if (event.timeStamp - _last > wheelRest) _owner = null;
    _owner ??= asking;
    if (!identical(_owner, asking)) return false;
    _last = event.timeStamp;
    return true;
  }

  void _give(PointerSignalEvent event) {
    _owner = this;
    _last = event.timeStamp;
  }

  void _scrollPage(PointerSignalEvent event) {
    if (event is! PointerScrollEvent || !_page.hasClients) return;
    _page.position.pointerScroll(event.scrollDelta.dy);
  }
}

class const WheelPage({
  super.key,
  required final ScrollController scroll,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<WheelPage> createState() => _WheelPageState();
}

class _WheelPageState() extends State<WheelPage> {
  late final _latch = WheelLatch(widget.scroll);

  void _signal(PointerSignalEvent event) {
    if (event is! PointerScrollEvent) return;
    final inside = _latch._owner is _WheelInsideState;
    if (!inside || _latch._last != event.timeStamp) _latch._give(event);
  }

  @override
  Widget build(BuildContext context) => _WheelScope(
    latch: _latch,
    child: Listener(onPointerSignal: _signal, child: widget.child),
  );
}

class const _WheelScope({required final WheelLatch latch, required super.child})
    extends InheritedWidget {
  @override
  bool updateShouldNotify(_WheelScope old) => !identical(latch, old.latch);
}

class const WheelInside({
  super.key,
  required final bool Function(Offset global) chains,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<WheelInside> createState() => _WheelInsideState();
}

class _WheelInsideState() extends State<WheelInside> {
  WheelLatch? _latch;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _latch = context.dependOnInheritedWidgetOfExactType<_WheelScope>()?.latch;
  }

  void _before(PointerSignalEvent event) {
    final latch = _latch;
    if (latch == null || event is! PointerScrollEvent) return;
    if (widget.chains(event.position) || latch._take(this, event)) return;
    GestureBinding.instance.pointerSignalResolver.register(
      event,
      latch._scrollPage,
    );
  }

  void _after(PointerSignalEvent event) {
    final latch = _latch;
    if (latch == null || event is! PointerScrollEvent) return;
    GestureBinding.instance.pointerSignalResolver.register(
      event,
      widget.chains(event.position) ? latch._scrollPage : (_) {},
    );
  }

  @override
  Widget build(BuildContext context) => Listener(
    onPointerSignal: _after,
    child: Stack(
      fit: .passthrough,
      children: [
        widget.child,
        Positioned.fill(
          child: Listener(behavior: .translucent, onPointerSignal: _before),
        ),
      ],
    ),
  );
}
