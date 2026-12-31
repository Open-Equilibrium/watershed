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
  double get maxFlingVelocity => 4500;

  @override
  Simulation? createBallisticSimulation(
    ScrollMetrics position,
    double velocity,
  ) => switch (super.createBallisticSimulation(position, velocity)) {
    ClampingScrollSimulation() => _Glide(
      position: position.pixels,
      velocity: velocity,
      ahead: SchedulerBinding.instance.schedulerPhase == .idle
          ? 1 / (view.display.refreshRate > 0 ? view.display.refreshRate : 60)
          : 0,
    ),
    final other => other,
  };
}

class _Glide({
  required super.position,
  required super.velocity,
  required final double ahead,
}) extends ClampingScrollSimulation {
  this : super(friction: 0.011);

  @override
  double x(double time) => super.x(time + ahead);

  @override
  double dx(double time) => super.dx(time + ahead);

  @override
  bool isDone(double time) => super.isDone(time + ahead);
}
