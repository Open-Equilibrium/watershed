import 'package:flutter/widgets.dart';

Rect pageRect(BuildContext within, BuildContext overlaid) {
  final overlay = Overlay.of(overlaid).context.findRenderObject()! as RenderBox;
  final page = Scrollable.maybeOf(within)?.context.findRenderObject();
  return page is RenderBox && page.hasSize && page.attached
      ? page.localToGlobal(.zero, ancestor: overlay) & page.size
      : Offset.zero & overlay.size;
}
