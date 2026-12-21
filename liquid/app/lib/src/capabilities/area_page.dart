import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/page_view.dart' show pageTitleTop;
import 'area_header.dart';

class AreaPage extends StatelessWidget {
  const AreaPage({
    super.key,
    required this.header,
    required this.title,
    required this.children,
    this.muted = false,
  });

  final AreaHeader header;
  final String title;
  final bool muted;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      header,
      Expanded(
        child: SingleChildScrollView(
          padding: const EdgeInsets.fromLTRB(
            40,
            pageTitleTop,
            WsMetrics.reviewMargin,
            WsMetrics.space8,
          ),
          child: Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: readingWidth),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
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

class AreaBar extends StatelessWidget {
  const AreaBar({
    super.key,
    required this.leading,
    required this.line,
    this.action,
  });

  final Widget leading;
  final List<(String, bool)> line;
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      constraints: const BoxConstraints(minHeight: 40),
      margin: const EdgeInsets.only(
        top: WsMetrics.space3,
        bottom: WsMetrics.space4,
      ),
      padding: const EdgeInsetsDirectional.only(
        start: WsMetrics.space3,
        end: WsMetrics.space1,
        top: WsMetrics.space1,
        bottom: WsMetrics.space1,
      ),
      decoration: BoxDecoration(
        color: ws.hoverCard,
        borderRadius: BorderRadius.circular(WsMetrics.radius),
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: 10 - buttonPadding,
        children: [
          SizedBox(
            height: WsMetrics.rowMenu,
            child: Center(child: leading),
          ),
          Expanded(
            child: Wrap(
              alignment: WrapAlignment.spaceBetween,
              runAlignment: WrapAlignment.center,
              spacing: WsMetrics.space3,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Container(
                  constraints: const BoxConstraints(
                    minHeight: WsMetrics.rowMenu,
                  ),
                  padding: const EdgeInsetsDirectional.only(
                    start: buttonPadding,
                  ),
                  child: Align(
                    alignment: AlignmentDirectional.centerStart,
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
