import 'package:flutter/material.dart';

import '../../rust/api/workspace.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import 'section_model.dart';

const outlineMinimum = 3;

int headingLevel(BridgeTextStyle style) => switch (style) {
  BridgeTextStyle.heading1 => 1,
  BridgeTextStyle.heading2 => 2,
  BridgeTextStyle.heading3 => 3,
  _ => 0,
};

class SectionOutline extends StatefulWidget {
  const SectionOutline({super.key, required this.model, required this.onJump});

  final SectionModel model;
  final void Function(int para) onJump;

  @override
  State<SectionOutline> createState() => _SectionOutlineState();
}

class _SectionOutlineState extends State<SectionOutline> {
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
            padding: const EdgeInsets.all(WsMetrics.space2),
            decoration: BoxDecoration(
              color: _open ? ws.canvas : null,
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
              border: _open ? Border.all(color: ws.border) : null,
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final para in headings)
                  if (_open)
                    GestureDetector(
                      key: Key('outline heading $para'),
                      onTap: () => widget.onJump(para),
                      child: Padding(
                        padding: EdgeInsets.only(
                          left: 12.0 * (headingLevel(paras[para].style) - 1),
                          bottom: WsMetrics.space1,
                        ),
                        child: Text(
                          paras[para].text,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: WsMetrics.fsSmall,
                            color: ws.text,
                          ),
                        ),
                      ),
                    )
                  else
                    Container(
                      key: Key('outline dash $para'),
                      width: 12,
                      height: 2,
                      margin: const EdgeInsets.only(bottom: WsMetrics.space1),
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
