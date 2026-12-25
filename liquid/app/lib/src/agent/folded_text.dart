import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

import '../controls.dart';
import '../found_text.dart';

const foldedHeight = 176.0;

class const Unfolded() extends Notification;

class const FoldedText({
  super.key,
  required final Color color,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<FoldedText> createState() => _FoldedTextState();
}

class _FoldedTextState() extends State<FoldedText> {
  var _open = false;
  var _tall = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (FoundText.of(context)?.active != null) _open = true;
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .end,
    mainAxisSize: .min,
    children: [
      _FoldBox(
        open: _open,
        color: widget.color,
        onTall: (tall) {
          if (mounted) setState(() => _tall = tall);
        },
        child: NotificationListener<Unfolded>(
          onNotification: (_) {
            setState(() => _open = true);
            return true;
          },
          child: widget.child,
        ),
      ),
      if (_tall)
        GhostButton(
          label: _open ? 'Show less' : 'Show full message',
          onPressed: () => setState(() => _open = !_open),
        ),
    ],
  );
}

class const _FoldBox({
  required final bool open,
  required final Color color,
  required final ValueChanged<bool> onTall,
  required super.child,
}) extends SingleChildRenderObjectWidget {
  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderFoldBox(open, color, onTall);

  @override
  void updateRenderObject(BuildContext context, _RenderFoldBox renderObject) =>
      renderObject
        ..open = open
        ..color = color
        ..onTall = onTall;
}

class _RenderFoldBox(
  var bool _open,
  var Color _color,
  var ValueChanged<bool> onTall,
) extends RenderProxyBox {
  static const _fade = 28.0;

  var _tall = false;

  set open(bool value) {
    if (value == _open) return;
    _open = value;
    markNeedsLayout();
  }

  set color(Color value) {
    if (value == _color) return;
    _color = value;
    markNeedsPaint();
  }

  bool get _folded => _tall && !_open;

  @override
  void performLayout() {
    child!.layout(constraints.loosen(), parentUsesSize: true);
    final full = child!.size;
    final tall = full.height >= foldedHeight * 2;
    if (tall != _tall) {
      _tall = tall;
      WidgetsBinding.instance.addPostFrameCallback((_) => onTall(tall));
    }
    size = constraints.constrain(
      _folded ? Size(full.width, foldedHeight) : full,
    );
  }

  @override
  bool hitTest(BoxHitTestResult result, {required Offset position}) =>
      size.contains(position) && super.hitTest(result, position: position);

  @override
  Rect? describeApproximatePaintClip(RenderObject child) =>
      _folded ? Offset.zero & size : null;

  @override
  void paint(PaintingContext context, Offset offset) {
    if (!_folded) return super.paint(context, offset);
    context.pushClipRect(needsCompositing, offset, Offset.zero & size, (
      context,
      offset,
    ) {
      super.paint(context, offset);
      final fade = Rect.fromLTWH(
        offset.dx,
        offset.dy + size.height - _fade,
        size.width,
        _fade,
      );
      context.canvas.drawRect(
        fade,
        Paint()
          ..shader = LinearGradient(
            begin: .topCenter,
            end: .bottomCenter,
            colors: [_color.withValues(alpha: 0), _color],
          ).createShader(fade),
      );
    });
  }
}
