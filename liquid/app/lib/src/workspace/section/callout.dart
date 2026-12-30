import 'package:flutter/material.dart';

import '../../controls.dart';
import '../../editing/line_list.dart';
import '../../menu.dart';
import '../../rust/api/section.dart';
import '../../theme/icons.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';

(String, IconData) _named(BridgeCalloutKind kind) => switch (kind) {
  .note => ('Note', LucideIcons.info),
  .tip => ('Tip', LucideIcons.lightbulb),
  .important => ('Important', LucideIcons.messageSquareWarning),
  .warning => ('Warning', LucideIcons.triangleAlert),
  .caution => ('Caution', LucideIcons.octagonAlert),
};

List<MenuEntry> calloutMenu(
  BridgeCalloutKind chosen,
  ValueChanged<BridgeCalloutKind?> onChosen,
) => [
  for (final kind in BridgeCalloutKind.values)
    if (_named(kind) case (final name, final icon))
      MenuRow(
        label: name,
        icon: icon,
        checked: kind == chosen,
        onTap: () => onChosen(kind),
      ),
  const MenuDivider(),
  MenuRow(label: 'Remove callout', onTap: () => onChosen(null)),
];

const _icon = 24.0;
const _pad = WsMetrics.space4;

typedef CalloutEdges = ({bool begins, bool ends});

extension CalloutInsets on CalloutEdges {
  EdgeInsets get margin => .only(
    top: begins ? WsMetrics.space1 : 0,
    bottom: ends ? WsMetrics.space3 : 0,
  );
  EdgeInsets get padding =>
      .fromLTRB(_pad, begins ? _pad : 0, _pad, ends ? _pad : 0);
  EdgeInsets get insets =>
      margin + padding + const EdgeInsets.only(left: _icon + WsMetrics.space3);
}

class const CalloutPart(
  final BridgeCalloutKind kind,
  final CalloutEdges edges, {
  super.key,
  required final Widget child,
  final ValueChanged<BuildContext>? onKind,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    const corner = Radius.circular(WsMetrics.radius);
    return Container(
      margin: edges.margin,
      padding: edges.padding,
      decoration: BoxDecoration(
        color: switch (kind) {
          .warning => ws.warningSubtle,
          .caution => ws.dangerSubtle,
          _ => ws.raised,
        },
        borderRadius: .vertical(
          top: edges.begins ? corner : .zero,
          bottom: edges.ends ? corner : .zero,
        ),
      ),
      child: Row(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space3,
        children: [
          SizedBox(
            width: _icon,
            height: edges.begins ? _icon : 0,
            child: edges.begins ? Builder(builder: _kind) : null,
          ),
          Expanded(child: child),
        ],
      ),
    );
  }

  Widget _kind(BuildContext context) {
    final ws = context.ws;
    final (name, icon) = _named(kind);
    final color = switch (kind) {
      .note || .tip => ws.textMuted,
      .important => ws.text,
      .warning => ws.warning,
      .caution => ws.danger,
    };
    final change = onKind;
    if (change == null) {
      final glyph = Icon(icon, size: WsMetrics.iconMd, color: color);
      return Tooltip(
        message: name,
        excludeFromSemantics: true,
        child: Semantics(container: true, label: name, child: glyph),
      );
    }
    final button = LiquidIconButton(
      icon: icon,
      color: color,
      tooltip: name,
      semanticsLabel: '$name, change kind',
      size: _icon,
      canRequestFocus: false,
      onPressed: () => change(context),
      shape: const RoundedRectangleBorder(
        borderRadius: .all(.circular(WsMetrics.space1)),
      ),
    );
    return Semantics(container: true, child: LineSolid(child: button));
  }
}
