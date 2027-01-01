part of 'line_field.dart';

class const _Built(
  final int line,
  final String text,
  final LineLook look,
  final Widget widget,
);

class const _LineDelegate(final LineFieldState field)
    extends SliverChildDelegate {
  @override
  Widget? build(BuildContext context, int index) {
    if (index < 0 || index >= field._lines.count) return null;
    final id = field._ids[index];
    field._indexes[id] = index;
    final text = field._lines.shown(index);
    final look = field._lookOf(index);
    final built = field._built[id];
    if (built != null &&
        built.line == index &&
        built.text == text &&
        built.look == look) {
      return built.widget;
    }
    final widget = AutomaticKeepAlive(
      key: ValueKey(id),
      child: _LineView(
        field: field,
        id: id,
        line: index,
        look: look,
        map: LineMap(look, text),
      ),
    );
    field._built[id] = _Built(index, text, look, widget);
    return widget;
  }

  @override
  int get estimatedChildCount => field._lines.count;

  @override
  int? findIndexByKey(Key key) =>
      key is ValueKey<int> ? field._indexes[key.value] : null;

  @override
  bool shouldRebuild(_LineDelegate oldDelegate) => true;
}

class const _LineView({
  required final LineFieldState field,
  required final int id,
  required final int line,
  required final LineLook look,
  required final LineMap map,
}) extends StatefulWidget {
  @override
  State<_LineView> createState() => _LineViewState();
}

class _LineViewState()
    extends State<_LineView>
    with AutomaticKeepAliveClientMixin {
  var _row = false;

  RenderBox? get root {
    final box = context.findRenderObject();
    return box is RenderBox ? box : null;
  }

  void refresh() {
    if (!wantKeepAlive &&
        SchedulerBinding.instance.schedulerPhase == .postFrameCallbacks) {
      scheduleMicrotask(() {
        if (mounted) updateKeepAlive();
      });
    } else {
      updateKeepAlive();
    }
  }

  @override
  bool get wantKeepAlive => _row || widget.field._heldLine == widget.id;

  @override
  void initState() {
    super.initState();
    widget.field._states[widget.id] = this;
  }

  @override
  void dispose() {
    final field = widget.field;
    if (field._states[widget.id] == this) {
      field._states.remove(widget.id);
      field._indexes.remove(widget.id);
      field._built.remove(widget.id);
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final _LineView(:field, :id, :line, :look, :map) = widget;
    final host = field.widget;
    final wrap = look.wrap ?? host.wrap;
    final row = host.row?.call(context, line);
    if (_row != (row != null)) {
      _row = row != null;
      updateKeepAlive();
    }
    super.build(context);
    final style = field._style.merge(look.style);
    final scaler = MediaQuery.textScalerOf(context);
    Widget text = RepaintBoundary(
      child: LineText(
        id: id,
        owner: field,
        map: map,
        wrap: wrap,
        letters: host.prose ? scaler.scale(style.fontSize!) : null,
        child: LineParagraph(
          text: map.span(style, field.hovered),
          textDirection: look.direction ?? Directionality.of(context),
          textScaler: scaler,
          softWrap: wrap,
          strutStyle: host.prose
              ? null
              : .fromTextStyle(style, forceStrutHeight: true),
        ),
      ),
    );
    if (look.frame case final frame?) text = frame(text);
    if (look.padding != .zero) {
      text = Padding(padding: look.padding, child: text);
    }
    if (host.gutter case final gutter?) {
      text = Row(
        crossAxisAlignment: .start,
        children: [
          LineSolid(child: gutter(context, line)),
          Expanded(child: text),
        ],
      );
    }
    if (look.color case final color?) {
      text = ColoredBox(color: color, child: text);
    }
    return LineThrough(
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          text,
          if (row != null) LineSolid(child: row),
        ],
      ),
    );
  }
}

class const _LineFieldView(final LineFieldState field) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final host = field.widget;
    final whole = field._whole;
    final padding = host.padding;
    Widget layers(Widget lines) => Stack(
      key: field._view,
      fit: .passthrough,
      children: [
        Positioned.fill(child: _LineSurface(field)),
        if (field._value.text.isEmpty && host.hint != null)
          IgnorePointer(
            child: ExcludeSemantics(
              child: Padding(
                padding: padding,
                child: Text(
                  host.hint!,
                  style: field._style.copyWith(
                    color: context.ws.textPlaceholder,
                  ),
                ),
              ),
            ),
          ),
        lines,
      ],
    );
    final slivers = [
      SliverPadding(
        padding: padding,
        sliver: LineList(
          delegate: _LineDelegate(field),
          heights: field._heights,
          resized: field._resized,
        ),
      ),
    ];
    Widget lines = whole
        ? layers(_Whole(field: field, slivers: slivers))
        : Scrollable(
            key: field._scrollable,
            controller: field._scroll,
            viewportBuilder: (context, offset) => layers(
              host.height == .fill
                  ? Viewport(offset: offset, slivers: slivers)
                  : ShrinkWrappingViewport(offset: offset, slivers: slivers),
            ),
          );
    if (!host.wrap) {
      final column = lines;
      lines = Scrollbar(
        controller: field._across,
        notificationPredicate: (notification) =>
            notification.metrics.axis == .horizontal,
        child: Scrollable(
          key: field._scrollableAcross,
          controller: field._across,
          axisDirection: .right,
          viewportBuilder: (context, offset) =>
              _Sideways(field: field, offset: offset, child: column),
        ),
      );
    }
    return TextFieldTapRegion(
      onTapOutside: (event) {
        if (!field._focused) return;
        field._invoke(
          EditableTextTapOutsideIntent(
            focusNode: host.focusNode,
            pointerDownEvent: event,
          ),
        );
      },
      child: NotificationListener<ScrollUpdateNotification>(
        onNotification: (_) {
          field
            .._hideMenu()
            .._place();
          return false;
        },
        child: ConstrainedBox(
          constraints: BoxConstraints(
            minHeight: host.height == .fill
                ? 0
                : host.minLines * field._lineHeight + padding.vertical,
          ),
          child: lines,
        ),
      ),
    );
  }
}

class const _Sideways({
  required final LineFieldState field,
  required final ViewportOffset offset,
  required super.child,
}) extends SingleChildRenderObjectWidget {
  @override
  RenderObject createRenderObject(BuildContext context) {
    field._follow(offset);
    return _RenderSideways(field);
  }

  @override
  void updateRenderObject(BuildContext context, _RenderSideways renderObject) {
    field._follow(offset);
    renderObject.markNeedsLayout();
  }

  @override
  void didUnmountRenderObject(RenderObject renderObject) {
    field._follow(null);
  }
}

class _RenderSideways(final LineFieldState field) extends RenderProxyBox {
  @override
  void performLayout() {
    super.performLayout();
    field._sizeAcross();
  }
}

class const _Whole({
  required final LineFieldState field,
  required final List<Widget> slivers,
}) extends StatefulWidget {
  @override
  State<_Whole> createState() => _WholeState();
}

class _WholeState() extends State<_Whole> {
  final _offset = _WindowOffset();
  final _box = GlobalKey();
  ScrollPosition? _outer;
  double? _origin;
  var _waiting = false;

  _RenderWhole? get _render =>
      _box.currentContext?.findRenderObject() as _RenderWhole?;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final outer = Scrollable.maybeOf(context, axis: .vertical)?.position;
    if (outer == _outer) return;
    _outer?.removeListener(_scrolled);
    _outer = outer?..addListener(_scrolled);
    _origin = null;
  }

  @override
  void dispose() {
    _outer?.removeListener(_scrolled);
    _offset.dispose();
    super.dispose();
  }

  void _scrolled() {
    final outer = _outer;
    final origin = _origin;
    if (outer == null || origin == null || !outer.hasPixels) return;
    final padding = widget.field.widget.padding.vertical;
    final total = widget.field._heights.total + padding;
    if (widget.field.widget.onVisible case final visible?) {
      final heights = widget.field._heights;
      final top = outer.pixels - origin - widget.field.widget.padding.top;
      final bottom = top + outer.viewportDimension;
      if (bottom <= 0 || top >= heights.total) {
        visible(0, 0);
      } else {
        visible(
          heights.at(top),
          heights.at(bottom - precisionErrorTolerance) + 1,
        );
      }
    }
    final most = max(0.0, total - outer.viewportDimension);
    _offset.slide(clampDouble(outer.pixels - origin, 0, most));
    if (_render case final box? when box.shown != _offset.painted) {
      box.markNeedsPaint();
    }
  }

  void _settle() {
    if (_waiting) return;
    _waiting = true;
    SchedulerBinding.instance.addPostFrameCallback((_) {
      _waiting = false;
      final box = _render;
      final outer = _outer;
      if (!mounted || box == null || !box.attached || outer == null) return;
      final viewport = RenderAbstractViewport.maybeOf(box);
      if (viewport == null || !outer.hasViewportDimension) return;
      _origin = viewport.getOffsetToReveal(box, 0).offset;
      final late = _offset.takeLate();
      if (late != 0) {
        outer.jumpTo(outer.pixels + late);
      } else {
        _scrolled();
      }
      box.refit();
    });
  }

  @override
  Widget build(BuildContext context) => _WholeBox(
    key: _box,
    field: widget.field,
    offset: _offset,
    window: () {
      final outer = _outer;
      if (outer == null) return .infinity;
      return outer.hasViewportDimension
          ? outer.viewportDimension
          : MediaQuery.sizeOf(context).height;
    },
    settle: _settle,
    child: Viewport(offset: _offset, slivers: widget.slivers),
  );
}

class _WindowOffset() extends ViewportOffset {
  var _pixels = 0.0;
  var _late = 0.0;

  double get painted => _pixels - _late;

  double takeLate() {
    final late = _late;
    _late = 0;
    return late;
  }

  void slide(double pixels) {
    if (pixels == _pixels) return;
    _pixels = pixels;
    notifyListeners();
  }

  @override
  double get pixels => _pixels;

  @override
  bool get hasPixels => true;

  @override
  bool applyViewportDimension(double viewportDimension) => true;

  @override
  bool applyContentDimensions(double minScrollExtent, double maxScrollExtent) =>
      true;

  @override
  void correctBy(double correction) {
    _pixels += correction;
    _late += correction;
  }

  @override
  void jumpTo(double pixels) => slide(pixels);

  @override
  Future<void> animateTo(
    double to, {
    required Duration duration,
    required Curve curve,
  }) async => slide(to);

  @override
  ScrollDirection get userScrollDirection => .idle;

  @override
  bool get allowImplicitScrolling => false;
}

class const _WholeBox({
  super.key,
  required final LineFieldState field,
  required final _WindowOffset offset,
  required final double Function() window,
  required final VoidCallback settle,
  required super.child,
}) extends SingleChildRenderObjectWidget {
  @override
  _RenderWhole createRenderObject(BuildContext context) =>
      _RenderWhole(field, offset, window, settle);

  @override
  void updateRenderObject(BuildContext context, _RenderWhole renderObject) =>
      renderObject.markNeedsLayout();
}

class _RenderWhole(
  final LineFieldState field,
  final _WindowOffset offset,
  final double Function() window,
  final VoidCallback settle,
) extends RenderProxyBox {
  double get _total => field._heights.total + field.widget.padding.vertical;

  void refit() {
    final height = constraints.constrainHeight(_total);
    if ((size.height - height).abs() > precisionErrorTolerance ||
        _layers != min(window(), _total)) {
      markNeedsLayout();
    }
  }

  var _layers = 0.0;
  double? shown;

  @override
  void performLayout() {
    for (
      var fits = false;
      !fits;
      fits = _layers >= min(window(), _total) - precisionErrorTolerance
    ) {
      _layers = min(window(), _total);
      child!.layout(
        BoxConstraints.tightFor(width: constraints.maxWidth, height: _layers),
      );
    }
    size = constraints.constrain(Size(constraints.maxWidth, _total));
    settle();
  }

  Offset get _at => Offset(0, offset.painted);

  @override
  void applyPaintTransform(RenderBox child, Matrix4 transform) =>
      transform.translateByDouble(0, offset.painted, 0, 1);

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      result.addWithPaintOffset(
        offset: _at,
        position: position,
        hitTest: (result, position) =>
            child!.hitTest(result, position: position),
      );

  @override
  void paint(PaintingContext context, Offset offset) {
    shown = this.offset.painted;
    context.paintChild(child!, offset + _at);
    settle();
  }
}
