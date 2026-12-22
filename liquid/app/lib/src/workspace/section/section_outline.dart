import 'package:flutter/material.dart';

import '../../rust/api/workspace.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import 'section_model.dart';

const outlineMinimum = 3;

int headingLevel(BridgeTextStyle style) => switch (style) {
  .heading1 => 1,
  .heading2 => 2,
  .heading3 => 3,
  _ => 0,
};

class const SectionOutline({
  super.key,
  required final SectionModel model,
  required final void Function(int para) onJump,
}) extends StatefulWidget {
  @override
  State<SectionOutline> createState() => _SectionOutlineState();
}

class _SectionOutlineState() extends State<SectionOutline> {
  var _open = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ListenableBuilder(
      listenable: widget.model,
      builder: (context, _) {
        final paras = widget.model.paras;
        final headings = [
          for (var para = 0; para < paras.length; para++)
            if (headingLevel(paras[para].style) > 0) para,
        ];
        if (headings.length < outlineMinimum) return const SizedBox.shrink();
        return MouseRegion(
          onEnter: (_) => setState(() => _open = true),
          onExit: (_) => setState(() => _open = false),
          child: AnimatedContainer(
            duration: WsMetrics.motionFast,
            curve: WsMetrics.ease,
            width: _open ? 200 : 24,
            padding: const .all(WsMetrics.space2),
            decoration: roundedBox(
              _open ? ws.card : null,
              border: _open ? ws.border : null,
            ),
            child: Column(
              crossAxisAlignment: .start,
              mainAxisSize: .min,
              children: [
                for (final para in headings)
                  if (_open)
                    GestureDetector(
                      key: Key('outline heading $para'),
                      onTap: () => widget.onJump(para),
                      child: Padding(
                        padding: .only(
                          left: 12.0 * (headingLevel(paras[para].style) - 1),
                          bottom: WsMetrics.space1,
                        ),
                        child: Text(
                          paras[para].text,
                          maxLines: 1,
                          overflow: .ellipsis,
                          style: smallStyle(ws.text),
                        ),
                      ),
                    )
                  else
                    Container(
                      key: Key('outline dash $para'),
                      width: 12,
                      height: 2,
                      margin: const .only(bottom: WsMetrics.space1),
                      color: ws.textFaint,
                    ),
              ],
            ),
          ),
        );
      },
    );
  }
}
