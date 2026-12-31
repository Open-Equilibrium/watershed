import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';

const linuxReach = 120 / 53;

mixin LinuxTouchpadReach on GestureBinding {
  int? _glidingView;

  @override
  void handlePointerEvent(PointerEvent event) {
    if (defaultTargetPlatform == .linux) {
      if (event is PointerPanZoomEndEvent) _glidingView = event.viewId;
      if (event is PointerDownEvent && event.viewId == _glidingView) {
        _glidingView = null;
        super.handlePointerEvent(
          PointerScrollInertiaCancelEvent(
            viewId: event.viewId,
            timeStamp: event.timeStamp,
            position: event.position,
            kind: event.kind,
            device: event.device,
          ),
        );
      }
      if (event is PointerPanZoomUpdateEvent &&
          event.scale == 1 &&
          event.rotation == 0) {
        event = PointerPanZoomUpdateEvent(
          viewId: event.viewId,
          timeStamp: event.timeStamp,
          device: event.device,
          pointer: event.pointer,
          position: event.position,
          embedderId: event.embedderId,
          pan: event.pan * linuxReach,
          panDelta: event.panDelta * linuxReach,
        );
      }
    }
    super.handlePointerEvent(event);
  }
}

class const LiquidScrollBehavior() extends MaterialScrollBehavior {
  @override
  ScrollPhysics getScrollPhysics(BuildContext context) =>
      switch (getPlatform(context)) {
        .linux => _LinuxPhysics(
          View.of(context),
          parent: const RangeMaintainingScrollPhysics(),
        ),
        _ => super.getScrollPhysics(context),
      };
}

class const _LinuxPhysics(final FlutterView view, {super.parent})
    extends ClampingScrollPhysics {
  @override
  _LinuxPhysics applyTo(ScrollPhysics? ancestor) =>
      _LinuxPhysics(view, parent: buildParent(ancestor));

  @override
  double get maxFlingVelocity => double.infinity;

  @override
  Simulation? createBallisticSimulation(
    ScrollMetrics position,
    double velocity,
  ) => switch (super.createBallisticSimulation(position, velocity)) {
    ClampingScrollSimulation() => _Glide(
      position: position.pixels,
      velocity: velocity,
      viewport:
          (position.axis == .vertical
              ? view.physicalSize.height
              : view.physicalSize.width) /
          view.devicePixelRatio,
      ahead: SchedulerBinding.instance.schedulerPhase == .idle
          ? 1 / (view.display.refreshRate > 0 ? view.display.refreshRate : 60)
          : 0,
    ),
    final other => other,
  };
}

class _Glide({
  required final double position,
  required final double velocity,
  required final double viewport,
  required final double ahead,
}) extends Simulation {
  static const _deceleration = 27.559 * 96;
  late final _speed = velocity.abs();
  late final _duration = math.min(2.0, _speed / 2300);
  late final _distance = _travel();
  late final _slope = velocity * _duration / _distance;
  late final _x1 = math.min(0.2, 1 / _slope);
  late final _y1 = math.min(1.0, 0.2 * _slope);

  double _travel() {
    final distance = _speed * _speed / (2 * _deceleration);
    final bound = 3 * viewport;
    if (distance <= bound) return velocity.sign * distance;
    final excess = _speed - math.sqrt(2 * _deceleration * bound);
    final travel = math.max(bound + 0.05 * excess, 0.295 * _speed);
    return velocity.sign * math.min(distance, travel);
  }

  double _bezier(double t, double a, double b) {
    final u = 1 - t;
    return t * (3 * u * (a * u + b * t) + t * t);
  }

  double _parameter(double time) {
    final elapsed = (time + ahead) / _duration;
    if (elapsed >= 1) return 1;
    if (elapsed <= 0) return 0;
    var low = 0.0;
    var high = 1.0;
    for (var i = 0; i < 24; i++) {
      final mid = (low + high) / 2;
      if (_bezier(mid, _x1, 0.55) < elapsed) {
        low = mid;
      } else {
        high = mid;
      }
    }
    return (low + high) / 2;
  }

  @override
  double x(double time) =>
      position + _distance * _bezier(_parameter(time), _y1, 1);

  @override
  double dx(double time) {
    final t = _parameter(time);
    final u = 1 - t;
    final dy = _y1 * u * u + 2 * (1 - _y1) * u * t;
    final dx = _x1 * u * u + 2 * (0.55 - _x1) * u * t + 0.45 * t * t;
    return _distance * dy / (_duration * dx);
  }

  @override
  bool isDone(double time) => time + ahead >= _duration;
}
