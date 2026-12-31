import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';

mixin LinuxWheelGlide on GestureBinding, SchedulerBinding {
  PointerScrollEvent? _wheel;
  var _left = Offset.zero;
  var _shift = false;
  var _pressed = false;
  int? _frame;

  bool get _modified {
    final keys = HardwareKeyboard.instance;
    return keys.isControlPressed || keys.isMetaPressed || keys.isAltPressed;
  }

  void _stop() {
    if (_frame != null) cancelFrameCallbackWithId(_frame!);
    _frame = null;
    _wheel = null;
    _left = .zero;
  }

  @override
  void handlePointerEvent(PointerEvent event) {
    if (defaultTargetPlatform != .linux) return super.handlePointerEvent(event);
    if (event is PointerDownEvent) _pressed = true;
    if (event is PointerUpEvent || event is PointerCancelEvent) {
      _pressed = false;
    }
    final old = _wheel;
    if (old != null &&
        (event is! PointerScrollEvent ||
            event.viewId != old.viewId ||
            event.device != old.device ||
            event.position != old.position ||
            _modified ||
            HardwareKeyboard.instance.isShiftPressed != _shift)) {
      _stop();
    }
    if (event is! PointerScrollEvent ||
        event.kind != .mouse ||
        _pressed ||
        _modified) {
      return super.handlePointerEvent(event);
    }
    final way = event.scrollDelta * 1.5;
    if (event.scrollDelta.distance < 40 ||
        platformDispatcher.accessibilityFeatures.disableAnimations) {
      _stop();
      return _scroll(event, way);
    }
    _shift = HardwareKeyboard.instance.isShiftPressed;
    _wheel = event;
    _left += way;
    if (_frame == null) _turn();
  }

  void _scroll(PointerScrollEvent event, Offset way) =>
      super.handlePointerEvent(
        PointerScrollEvent(
          viewId: event.viewId,
          timeStamp: event.timeStamp,
          kind: event.kind,
          device: event.device,
          position: event.position,
          scrollDelta: way,
          embedderId: event.embedderId,
          onRespond: event.respond,
        ),
      );

  void _turn() {
    _frame = null;
    if (_modified || HardwareKeyboard.instance.isShiftPressed != _shift) {
      return _stop();
    }
    final event = _wheel!;
    final part = _left.distance < 2 ? _left : _left / 4;
    _left -= part;
    if (_left == .zero) {
      _stop();
    } else {
      _frame = scheduleFrameCallback((_) => _turn());
    }
    _scroll(event, part);
  }
}
