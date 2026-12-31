import 'dart:math' as math;

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_control.dart';
import 'css_geometry.dart';
import 'css_input.dart';
import 'css_kinds.dart';
import 'css_scene.dart';
import 'css_touch.dart';
import 'css_upright.dart';

typedef Guard = bool Function(void Function() act);

class _PartData() extends ContainerBoxParentData<RenderBox> {
  Box? box;
  bool content = false;
}

class const ScenePart({
  super.key,
  required final Box box,
  required super.child,
  final bool content = false,
}) extends ParentDataWidget<_PartData> {
  @override
  void applyParentData(RenderObject renderObject) {
    final data = renderObject.parentData! as _PartData;
    if (identical(data.box, box) && data.content == content) return;
    data
      ..box = box
      ..content = content;
    renderObject.parent?.markNeedsLayout();
  }

  @override
  Type get debugTypicalAncestorWidgetClass => SceneView;
}

class const SceneView({
  super.key,
  required final Scene scene,
  required final CssInput input,
  required final Guard guard,
  required super.children,
}) extends MultiChildRenderObjectWidget {
  @override
  RenderScene createRenderObject(BuildContext context) =>
      RenderScene(scene, input, guard);

  @override
  void updateRenderObject(BuildContext context, RenderScene renderObject) {
    renderObject.markNeedsLayout();
  }
}

class RenderScene(final Scene scene, final CssInput input, final Guard guard)
    extends RenderBox
    with
        ContainerRenderObjectMixin<RenderBox, _PartData>,
        RenderBoxContainerDefaultsMixin<RenderBox, _PartData>
    implements MouseTrackerAnnotation, RenderAbstractViewport {
  late final _pan = PanGestureRecognizer(supportedDevices: {.trackpad})
    ..onUpdate = (details) {
      _panned(-details.delta);
    }
    ..onEnd = (details) => _fling(-details.velocity.pixelsPerSecond);
  PointerEvent? _wheeling;
  double _zoom = 1;
  late final _finger = FingerRecognizer(input.touch.wins);
  final _eager = EagerGestureRecognizer();
  final _late = <PointerEvent>[];
  Box? _scrolled;
  var _heavy = false;
  Rect? _spoken;
  SemanticsNode? _reading;
  Rect? get _window => childCount > 100 ? scene.band : null;
  bool get _renewed =>
      _window != null && defaultTargetPlatform == TargetPlatform.linux;

  void _panned(Offset by) {
    if (_wheeling case final event?) return input.wheel(event, by);
    if (_scrolled case final box?) input.scrolls.by(input.now(box), by);
  }

  void _fling(Offset speed) {
    final box = _wheeling == null ? _scrolled : null;
    if (box != null) input.scrolls.fling(input.now(box), speed);
  }

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    scene.addListener(_changed);
  }

  @override
  void detach() {
    scene.removeListener(_changed);
    super.detach();
  }

  final _clip = LayerHandle<ClipRectLayer>();

  @override
  void dispose() {
    _clip.layer = null;
    _pan.dispose();
    _eager.dispose();
    _finger.dispose();
    super.dispose();
  }

  void _changed() {
    if (_spoken != _window) {
      _reading = null;
      markNeedsSemanticsUpdate();
    }
    if (scene.relayout) markNeedsLayout();
    markNeedsPaint();
    if (scene.heavy != _heavy) {
      _heavy = scene.heavy;
      markNeedsCompositingBitsUpdate();
    }
  }

  @override
  void describeSemanticsConfiguration(SemanticsConfiguration config) {
    super.describeSemanticsConfiguration(config);
    config
      ..isSemanticBoundary = true
      ..explicitChildNodes = true;
  }

  @override
  void assembleSemanticsNode(
    SemanticsNode node,
    SemanticsConfiguration config,
    Iterable<SemanticsNode> children,
  ) {
    if (!_renewed) {
      return super.assembleSemanticsNode(node, config, children);
    }
    final reading = _reading ??= SemanticsNode();
    reading
      ..rect = semanticBounds
      ..updateWith(
        config: null,
        childrenInInversePaintOrder: children.toList(),
      );
    node.updateWith(config: config, childrenInInversePaintOrder: [reading]);
  }

  @override
  void clearSemantics() {
    _reading = null;
    super.clearSemantics();
  }

  @override
  void visitChildrenForSemantics(RenderObjectVisitor visitor) {
    final band = _spoken = _window;
    if (band == null) {
      _reading = null;
      return super.visitChildrenForSemantics(visitor);
    }
    final parts = getChildrenAsList();
    Box boxOf(RenderBox part) => (part.parentData! as _PartData).box!;
    final sides = [
      for (final part in parts)
        switch ((part.parentData! as _PartData).offset & boxOf(part).size) {
          final area when band.overlaps(area) => 0,
          final area => area.top < band.top ? -1 : 1,
        },
    ];
    for (final (index, part) in parts.indexed) {
      final side = sides[index];
      if (side == 0 ||
          sides.elementAtOrNull(index + 1) != side ||
          index == 0 ||
          sides[index - 1] != side ||
          !_leaves(boxOf(part))) {
        visitor(part);
      }
    }
  }

  static bool _leaves(Box text) =>
      text.isText &&
      text.parent?.tag == 'p' &&
      !text.chain.any(
        (up) =>
            up.props['aria-live'] != null ||
            up.style.positioned ||
            up.style.turns ||
            up.motion != null ||
            up.columns != null ||
            up.clips,
      );

  @override
  bool get alwaysNeedsCompositing => scene.heavy;

  @override
  bool get isRepaintBoundary => true;

  @override
  void setupParentData(RenderObject child) {
    if (child.parentData is! _PartData) child.parentData = _PartData();
  }

  @override
  void performLayout() {
    if (guard(_layout)) return;
    size = constraints.smallest;
    for (final child in getChildrenAsList()) {
      child.layout(BoxConstraints.tight(.zero));
    }
  }

  void _layout() {
    for (final child in getChildrenAsList()) {
      final data = child.parentData! as _PartData;
      if (!data.content) continue;
      data.box!.child = child;
      if (!scene.relayout) data.box!.layout?.dirty(data.box!);
    }
    scene.measure.widget = (box, room) {
      final child = box.child;
      if (child == null) return Size(room, 24);
      child.layout(BoxConstraints(maxWidth: room), parentUsesSize: true);
      return child.size;
    };
    final whole = scene.layout(constraints.maxWidth);
    size = constraints.constrain(whole);
    for (final child in getChildrenAsList()) {
      final data = child.parentData! as _PartData;
      final box = data.box!;
      final cut = box.cutBy;
      final own = data.content ? box.fieldRect.size : box.size;
      final room = BoxConstraints.tight(own);
      child.layout(
        cut == null ? room : room.enforce(.loose(cut.size)),
        parentUsesSize: true,
      );
      if (data.content) {
        box.childPlace = fieldPlace(box, child, scene.measure.shaper);
      }
      final at = box.global + (data.content ? box.childPlace : .zero);
      data.offset = cut == null ? at : _inside(cut, at, child.size);
    }
  }

  Offset _inside(Box text, Offset at, Size size) {
    final (start, room) = (text.global, text.size - size as Offset);
    final by = at - start;
    return start + Offset(by.dx.clamp(0, room.dx), by.dy.clamp(0, room.dy));
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    _clip.layer = context.pushClipRect(
      needsCompositing,
      offset,
      Offset.zero & size,
      (context, offset) {
        if (scene.relayout) return;
        final whole = Upright(getTransformTo(null).storage);
        scene.ink.scale = whole.scale * whole.grow * scene.scale;
        guard(() => scene.paint(context, offset));
      },
      oldLayer: _clip.layer,
    );
  }

  RenderObject? _partOf(RenderObject? part) {
    while (part != null && !identical(part.parent, this)) {
      part = part.parent;
    }
    return part;
  }

  @override
  RevealedOffset getOffsetToReveal(
    RenderObject target,
    double alignment, {
    Rect? rect,
    Axis? axis,
  }) {
    if (_partOf(target)?.parentData case _PartData(:final box?)) {
      input.land(input.now(box));
    }
    return RevealedOffset(offset: input.scrolls.page!.pixels, rect: .zero);
  }

  @override
  void showOnScreen({
    RenderObject? descendant,
    Rect? rect,
    Duration duration = .zero,
    Curve curve = Curves.ease,
  }) {
    final child = _partOf(descendant);
    final data = child?.parentData;
    var (from, area) = (descendant, rect);
    if (data case _PartData(:final box?, :final content)
        when !scene.relayout && scene.root != null) {
      input.scrolls.reveal(box, 'nearest', 'nearest', smooth: false);
      final asked = MatrixUtils.transformRect(
        descendant!.getTransformTo(child),
        rect ?? descendant.paintBounds,
      );
      final held = content ? asked.shift(box.childPlace) : asked;
      final inner = held.overlaps(box.rect) ? held.intersect(box.rect) : held;
      from = this;
      area = placed(scene.root!, box, inner);
    }
    super.showOnScreen(
      descendant: from,
      rect: area,
      duration: duration,
      curve: curve,
    );
  }

  @override
  bool hitTestSelf(Offset position) => true;

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) {
    if (scene.relayout) return false;
    final box = _field(position);
    final child = box?.child;
    if (box == null || child == null) return false;
    final local = scene.toLocal(box, position) - box.childPlace;
    return result.addWithPaintOffset(
      offset: position - local,
      position: position,
      hitTest: (result, _) => child.hitTest(result, position: local),
    );
  }

  Box? _field(Offset at) {
    final hit = scene.hit(at);
    if (hit == null) return null;
    return hit.tag == editorTag || hit.host.slides ? hit.host : hit;
  }

  @override
  void handleEvent(PointerEvent event, HitTestEntry entry) {
    final late = scene.relayout || _late.isNotEmpty;
    if (event is PointerDownEvent) {
      final own = late || _field(event.localPosition)?.child == null;
      (own ? _eager : _finger).addPointer(event);
    }
    if (!late) {
      guard(() => _handle(event));
    } else if (event is! PointerSignalEvent &&
        event is! PointerPanZoomStartEvent) {
      _late.add(event);
      if (_late.length == 1) {
        SchedulerBinding.instance.addPostFrameCallback((_) => _catchUp());
      }
    }
  }

  void _catchUp() {
    final events = _late.toList();
    _late.clear();
    if (!attached || scene.relayout) return;
    for (final event in events) {
      guard(() => _handle(event));
    }
  }

  void _handle(PointerEvent event) {
    switch (event) {
      case PointerDownEvent():
        input.down(event);
      case PointerHoverEvent() || PointerMoveEvent():
        input.move(event);
      case PointerUpEvent():
        input.up(event);
      case PointerCancelEvent():
        input.cancel(event);
      case PointerScrollEvent():
        final delta = event.scrollDelta * scene.scale;
        if (input.wheels(event.localPosition) ||
            input.scrollable(event.localPosition, delta) != null) {
          GestureBinding.instance.pointerSignalResolver.register(
            event,
            (_) => input.wheel(event, delta),
          );
        }
      case PointerPanZoomStartEvent():
        _scrolled =
            input.scrollable(event.localPosition, const Offset(0, 1)) ??
            input.scrollable(event.localPosition, const Offset(0, -1)) ??
            input.scrollable(event.localPosition, const Offset(1, 0)) ??
            input.scrollable(event.localPosition, const Offset(-1, 0));
        _wheeling = input.wheels(event.localPosition) ? event : null;
        if (_scrolled != null || _wheeling != null) {
          _pan.addPointerPanZoom(event);
        }
        _zoom = 1;
      case PointerPanZoomUpdateEvent():
        final by = -100 * math.log(event.scale / _zoom);
        if (_wheeling == null || by == 0 || !by.isFinite) return;
        _zoom = event.scale;
        input.wheel(_wheeling!, Offset(0, by), pinch: true);
    }
  }

  @override
  MouseCursor get cursor => input.cursor;

  @override
  PointerEnterEventListener? get onEnter => null;

  @override
  PointerExitEventListener? get onExit =>
      (event) => input.hover(event, left: true);

  @override
  bool get validForMouseTracker => attached;
}
