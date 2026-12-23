import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/page_view.dart' show pageTitleTop;
import 'area_header.dart';

class const AreaPage({
  super.key,
  required final AreaHeader header,
  required final String title,
  required final List<Widget> children,
  final bool muted = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    children: [
      header,
      Expanded(
        child: SingleChildScrollView(
          padding: const .fromLTRB(
            40,
            pageTitleTop,
            WsMetrics.reviewMargin,
            WsMetrics.space8,
          ),
          child: Align(
            alignment: .topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: readingWidth),
              child: Column(
                crossAxisAlignment: .stretch,
                children: [
                  Text(
                    title,
                    style: Theme.of(context).textTheme.displaySmall
                        ?.copyWith(color: muted ? context.ws.textMuted : null),
                  ),
                  ...children,
                ],
              ),
            ),
          ),
        ),
      ),
    ],
  );
}

class const AreaBar({
  super.key,
  required final Widget leading,
  required final List<(String, bool)> line,
  final Widget? action,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      constraints: const BoxConstraints(minHeight: 40),
      margin: const .only(top: WsMetrics.space3, bottom: WsMetrics.space4),
      padding: const EdgeInsetsDirectional.only(
        start: WsMetrics.space3,
        end: WsMetrics.space1,
        top: WsMetrics.space1,
        bottom: WsMetrics.space1,
      ),
      decoration: roundedBox(ws.hoverCard),
      child: Row(
        crossAxisAlignment: .start,
        spacing: 10 - buttonPadding,
        children: [
          SizedBox(
            height: WsMetrics.rowMenu,
            child: Center(child: leading),
          ),
          Expanded(
            child: Wrap(
              alignment: .spaceBetween,
              runAlignment: .center,
              spacing: WsMetrics.space3,
              crossAxisAlignment: .center,
              children: [
                Container(
                  constraints: const BoxConstraints(
                    minHeight: WsMetrics.rowMenu,
                  ),
                  padding: const EdgeInsetsDirectional.only(
                    start: buttonPadding,
                  ),
                  child: Align(
                    alignment: .centerStart,
                    widthFactor: 1,
                    heightFactor: 1,
                    child: _text(ws),
                  ),
                ),
                ?action,
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _text(WsPalette ws) => Text.rich(
    key: const Key('capability bar'),
    TextSpan(
      children: [
        for (final (text, strong) in line)
          TextSpan(
            text: text,
            style: strong
                ? TextStyle(color: ws.text, fontWeight: WsMetrics.fwSemibold)
                : null,
          ),
      ],
    ),
    style: TextStyle(
      fontSize: WsMetrics.fsUi,
      height: WsMetrics.lhUi / WsMetrics.fsUi,
      color: ws.textMuted,
    ),
  );
}

List<(String, bool)> strongNames(List<String> names, {String between = ', '}) =>
    [
      for (final (at, name) in names.indexed) ...[
        if (at > 0) (between, false),
        (name, true),
      ],
    ];
