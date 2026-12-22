import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../menu.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'sent_text.dart';

const _minimapMarkHeight = 2 + WsMetrics.space3;

List<List<ItemView>> _minimapMarks(List<ItemView> prompts, double height) {
  final room = height.isFinite
      ? (height / _minimapMarkHeight).floor()
      : prompts.length;
  final count = math.min(prompts.length, math.max(1, room));
  final marks = List.generate(count, (_) => <ItemView>[]);
  for (var index = 0; index < prompts.length; index++) {
    final mark = (index * (count - 1) / (prompts.length - 1)).round();
    marks[mark].add(prompts[index]);
  }
  return marks;
}

class Minimap extends StatefulWidget {
  const Minimap({
    super.key,
    required this.prompts,
    required this.persistent,
    required this.onJump,
  });

  static const gutter = 48.0;

  final List<ItemView> prompts;
  final bool persistent;
  final ValueChanged<ItemView> onJump;

  @override
  State<Minimap> createState() => _MinimapState();
}

class _MinimapState extends State<Minimap> {
  var _hovered = false;

  Future<void> _open(BuildContext mark, List<ItemView> group) async {
    if (group.length == 1) {
      widget.onJump(group.single);
      return;
    }
    final box = mark.findRenderObject()! as RenderBox;
    final chosen = await showContextMenu<ItemView>(
      context,
      box.localToGlobal(Offset(box.size.width, 0)),
      (choose) => [
        for (final prompt in group)
          MenuRow(
            label: sentPlainText(prompt.text.value),
            onTap: () => choose(prompt),
          ),
      ],
    );
    if (chosen != null && mounted) widget.onJump(chosen);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (widget.prompts.length < 2) return const SizedBox.shrink();
    return MouseRegion(
      opaque: false,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Opacity(
        opacity: widget.persistent || _hovered ? 1 : 0,
        child: Center(
          child: LayoutBuilder(
            builder: (context, box) => Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final group in _minimapMarks(
                  widget.prompts,
                  box.maxHeight,
                ))
                  Tooltip(
                    message: sentPlainText(group.first.text.value),
                    child: Builder(
                      builder: (mark) => InkWell(
                        onTap: () => unawaited(_open(mark, group)),
                        child: SizedBox(
                          width: WsMetrics.space7,
                          height: _minimapMarkHeight,
                          child: Center(
                            child: Container(
                              key: const Key('minimap mark'),
                              width: WsMetrics.space4,
                              height: 2,
                              color: ws.textFaint,
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
