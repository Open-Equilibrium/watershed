import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'composer.dart';

const inputClearance = actionAreaHeight + 2 * WsMetrics.space4;

class const InputLane({
  super.key,
  required final Widget? input,
  required final Widget child,
  final Widget? above,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final input = this.input;
    if (input == null) return child;
    return CustomMultiChildLayout(
      delegate: _LaneLayout(context.look.chatWidth.width),
      children: [
        LayoutId(id: _Part.content, child: child),
        LayoutId(id: _Part.input, child: input),
        if (above case final above?) LayoutId(id: _Part.above, child: above),
      ],
    );
  }
}

enum _Part() {
  content,
  input,
  above,
}

class _LaneLayout(final double widest) extends MultiChildLayoutDelegate {
  @override
  void performLayout(Size size) {
    final width = math.max(
      0.0,
      math.min(widest, size.width - 2 * WsMetrics.space4),
    );
    final input = layoutChild(
      _Part.input,
      BoxConstraints(
        minWidth: width,
        maxWidth: width,
        maxHeight: math.max(0, size.height - WsMetrics.space4),
      ),
    );
    positionChild(
      _Part.input,
      Offset(
        (size.width - width) / 2,
        size.height - WsMetrics.space4 - input.height,
      ),
    );
    final room = math.max(inputClearance, input.height + 2 * WsMetrics.space4);
    final content = math.max(0.0, size.height - room + inputClearance);
    layoutChild(_Part.content, .tight(Size(size.width, content)));
    positionChild(_Part.content, .zero);
    if (hasChild(_Part.above)) {
      final above = layoutChild(_Part.above, .loose(size));
      positionChild(
        _Part.above,
        Offset(
          (size.width - above.width) / 2,
          size.height -
              WsMetrics.space4 -
              input.height -
              WsMetrics.space1 -
              above.height,
        ),
      );
    }
  }

  @override
  bool shouldRelayout(_LaneLayout oldDelegate) => oldDelegate.widest != widest;
}
