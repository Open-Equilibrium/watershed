import 'package:flutter/material.dart';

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

EdgeInsets calloutInsets({required bool begins, required bool ends}) => .only(
  top: begins ? WsMetrics.space1 + WsMetrics.space4 : 0,
  bottom: ends ? WsMetrics.space3 + WsMetrics.space4 : 0,
  left: WsMetrics.space4 + _icon + WsMetrics.space3,
  right: WsMetrics.space4,
);

class const CalloutPart({
  super.key,
  required final BridgeCalloutKind kind,
  required final bool begins,
  required final bool ends,
  required final Widget child,
  final ValueChanged<BuildContext>? onKind,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    const corner = Radius.circular(WsMetrics.radius);
    return Container(
      margin: .only(
        top: begins ? WsMetrics.space1 : 0,
        bottom: ends ? WsMetrics.space3 : 0,
      ),
      padding: .only(
        left: WsMetrics.space4,
        right: WsMetrics.space4,
        top: begins ? WsMetrics.space4 : 0,
        bottom: ends ? WsMetrics.space4 : 0,
      ),
      decoration: BoxDecoration(
        color: switch (kind) {
          .warning => ws.warningSubtle,
          .caution => ws.dangerSubtle,
          _ => ws.raised,
        },
        borderRadius: .vertical(
          top: begins ? corner : .zero,
          bottom: ends ? corner : .zero,
        ),
      ),
      child: Row(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space3,
        children: [
          SizedBox(
            width: _icon,
            height: begins ? _icon : 0,
            child: begins ? _Kind(kind, onKind) : null,
          ),
          Expanded(child: child),
        ],
      ),
    );
  }
}

class const _Kind(
  final BridgeCalloutKind kind,
  final ValueChanged<BuildContext>? onTap,
) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final onTap = this.onTap;
    final (name, icon) = _named(kind);
    final symbol = Icon(
      icon,
      size: WsMetrics.iconMd,
      color: switch (kind) {
        .note || .tip => ws.textMuted,
        .important => ws.text,
        .warning => ws.warning,
        .caution => ws.danger,
      },
    );
    return Tooltip(
      message: name,
      excludeFromSemantics: true,
      child: Semantics(
        container: true,
        button: onTap != null,
        label: onTap == null ? name : '$name, change kind',
        child: onTap == null
            ? symbol
            : LineSolid(
                child: Material(
                  type: .transparency,
                  child: InkWell(
                    onTap: () => onTap(context),
                    canRequestFocus: false,
                    hoverColor: ws.hoverCard,
                    customBorder: const RoundedRectangleBorder(
                      borderRadius: .all(.circular(WsMetrics.space1)),
                    ),
                    child: symbol,
                  ),
                ),
              ),
      ),
    );
  }
}
