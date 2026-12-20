import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/tokens.g.dart';
import 'action_area.dart';

const inputClearance = actionAreaHeight + 2 * WsMetrics.space4;

class InputLane extends StatelessWidget {
  const InputLane({
    super.key,
    required this.input,
    required this.child,
    this.above,
  });

  final Widget? input;
  final Widget child;

  final Widget? above;

  @override
  Widget build(BuildContext context) {
    final input = this.input;
    if (input == null) return child;
    return CustomMultiChildLayout(
      delegate: _LaneLayout(),
      children: [
        LayoutId(id: _Part.content, child: child),
        LayoutId(id: _Part.input, child: input),
        if (above case final above?) LayoutId(id: _Part.above, child: above),
      ],
    );
  }
}

enum _Part { content, input, above }

class _LaneLayout extends MultiChildLayoutDelegate {
  @override
  void performLayout(Size size) {
    final width = math.max(
      0.0,
      math.min(readingWidth, size.width - 2 * WsMetrics.space4),
    );
    final input = layoutChild(
      _Part.input,
      BoxConstraints(minWidth: width, maxWidth: width, maxHeight: size.height),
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
    layoutChild(_Part.content, BoxConstraints.tight(Size(size.width, content)));
    positionChild(_Part.content, Offset.zero);
    if (hasChild(_Part.above)) {
      final above = layoutChild(_Part.above, BoxConstraints.loose(size));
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
  bool shouldRelayout(_LaneLayout oldDelegate) => false;
}
