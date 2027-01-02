import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';

bool get touchFirst => switch (defaultTargetPlatform) {
  .iOS || .android => true,
  _ => false,
};

class TableNote extends StatelessWidget {
  const TableNote({super.key, required this.name, required this.onOpen})
    : joined = null;

  const TableNote.joined({
    super.key,
    required List<String> this.joined,
    required this.onOpen,
  }) : name = '';

  final String name;
  final List<String>? joined;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final names = joined?.map(titled).join(', ');
    return Semantics(
      link: true,
      label: names == null
          ? 'Open the Table ${titled(name)}'
          : 'Choose the Tables: $names',
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        child: InkWell(
          key: const Key('table note'),
          onTap: onOpen,
          child: ExcludeSemantics(
            child: Text.rich(
              TextSpan(
                text: names == null ? 'Table: ' : 'Tables: ',
                children: [
                  TextSpan(
                    text: names ?? titled(name),
                    style: TextStyle(color: ws.textMuted),
                  ),
                ],
              ),
              maxLines: 1,
              overflow: .ellipsis,
              style: smallStyle(ws.textFaint),
            ),
          ),
        ),
      ),
    );
  }
}

class const SetupControl({
  super.key,
  required final IconData icon,
  required final String label,
  required final String? value,
  required final VoidCallback? onTap,
  final String? disabledReason,
  final bool compact = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final value = this.value;
    final named = value == null ? label : '$label: $value';
    Widget control({bool focused = false}) => FocusRing(
      shown: focused,
      shape: RoundedRectangleBorder(borderRadius: .circular(WsMetrics.radius)),
      child: Container(
        height: 26,
        padding: const .symmetric(horizontal: WsMetrics.space3),
        decoration: roundedBox(value == null ? null : ws.accentSubtle),
        child: LayoutBuilder(
          builder: (_, room) {
            if (compact && room.maxWidth < 78) {
              return Center(
                widthFactor: 1,
                child: OneLine(
                  value ?? label,
                  compactStyle(value == null ? ws.textMuted : ws.text),
                ),
              );
            }
            final alone = value == null || room.maxWidth < 100;
            return Row(
              mainAxisSize: .min,
              children: [
                Icon(
                  icon,
                  size: 14,
                  color: value == null ? ws.textMuted : ws.accent,
                ),
                const SizedBox(width: WsMetrics.space2),
                ConstrainedBox(
                  constraints: BoxConstraints(
                    maxWidth: math.max(
                      0,
                      room.maxWidth -
                          14 -
                          WsMetrics.space2 -
                          (alone ? 0 : WsMetrics.space1),
                    ),
                  ),
                  child: OneLine(
                    alone ? value ?? label : '$label:',
                    compactStyle(
                      alone && value != null ? ws.text : ws.textMuted,
                    ),
                  ),
                ),
                if (!alone) ...[
                  const SizedBox(width: WsMetrics.space1),
                  Flexible(child: OneLine(value, compactStyle(ws.text))),
                ],
              ],
            );
          },
        ),
      ),
    );
    if (onTap case final onTap?) {
      return ChromeButton(
        label: named,
        onPressed: onTap,
        builder: (context, hovered, focused) => control(focused: focused),
      );
    }
    final off = Semantics(
      button: true,
      enabled: false,
      label: named,
      child: ExcludeSemantics(child: control()),
    );
    final reason = disabledReason;
    return reason == null ? off : Tooltip(message: reason, child: off);
  }
}

typedef MenuSetting = ({
  IconData icon,
  String label,
  String value,
  String? note,
  VoidCallback onTap,
});

class const MoreMenu({
  super.key,
  required final List<(IconData, String, VoidCallback)> items,
  final List<(IconData, String, VoidCallback)> plain = const [],
  final MenuSetting Function()? setting,
  final bool visible = true,
  final double width = 220,
}) extends StatefulWidget {
  @override
  State<MoreMenu> createState() => _MoreMenuState();
}

class _MoreMenuState() extends State<MoreMenu> {
  final _menu = OverlayPortalController();

  void _changed() {
    if (mounted) setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    List<MenuEntry> entries(ValueChanged<VoidCallback> run) => [
      if (widget.setting?.call() case final setting?)
        MenuRow(
          icon: setting.icon,
          label: setting.label,
          detail: setting.value,
          wrap: setting.note != null,
          description: switch (setting.note) {
            null => null,
            final note => '${setting.value}. $note',
          },
          onTap: () => run(setting.onTap),
        ),
      for (final (icon, label, onTap) in widget.plain)
        MenuRow(icon: icon, label: label, onTap: () => run(onTap)),
      if ((widget.setting != null || widget.plain.isNotEmpty) &&
          widget.items.isNotEmpty)
        const MenuDivider(),
      for (final (icon, label, onTap) in widget.items)
        MenuRow(
          icon: icon,
          label: label,
          danger: true,
          onTap: () => run(onTap),
        ),
    ];
    return Revealed(
      shown: widget.visible || _menu.isShowing,
      child: MenuButton<VoidCallback>(
        controller: _menu,
        end: true,
        icon: LucideIcons.ellipsis,
        tooltip: 'More actions',
        width: widget.width,
        entries: entries,
        onSelected: (run) => run(),
        onOpen: _changed,
        onClose: _changed,
      ),
    );
  }
}

class const DependentsList(
  final List<BridgeDependent> dependents, {
  super.key,
  final String deleting = 'the Table',
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .start,
    children: [
      if (dependents.any((d) => d.kind != .unreadable))
        Padding(
          padding: const .only(top: WsMetrics.space3),
          child: Text(
            'Deleting $deleting also removes or changes:',
            style: DangerDialog.text(context),
          ),
        ),
      for (final dependent in dependents)
        Padding(
          padding: const .only(top: WsMetrics.space1),
          child: Text(
            dependentLine(dependent),
            style: DangerDialog.text(context),
          ),
        ),
    ],
  );

  static String dependentLine(BridgeDependent dependent) {
    final name = titled(dependent.name);
    return switch (dependent.kind) {
      .table => 'Table “$name”, deleted',
      .formula => 'Formula “$name”, shows an error',
      .link => 'Links in “$name” lose their targets',
      .app => 'App “$name”, loses its connection to the Table',
      .chart => 'Chart “$name”, shows no data',
      .view => 'View “$name”, loses its rows',
      .calculation => 'Calculation “$name”, shows an error',
      .ownAutomation => 'Automation “$name”, deleted',
      .unreadable => 'Unreadable',
      .workspaceAutomation => 'Automation “$name”, turned off, needs attention',
    };
  }
}

String rowCount(int rows) => '$rows ${rows == 1 ? 'row' : 'rows'}';

class const ClosedTablesNote({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      margin: const .only(bottom: WsMetrics.space2),
      padding: const .symmetric(
        horizontal: WsMetrics.space3,
        vertical: WsMetrics.space2,
      ),
      decoration: roundedBox(ws.subtle),
      child: Row(
        spacing: WsMetrics.space2,
        children: [
          Icon(LucideIcons.lock, size: 14, color: ws.textMuted),
          Expanded(
            child: Text(
              'Some Tables of this View are not open to you. Their rows are '
              'left out.',
              style: compactStyle(ws.textMuted),
            ),
          ),
        ],
      ),
    );
  }
}

class const TablePlaceholder(
  final String text, {
  super.key,
  final Widget? action,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      constraints: const BoxConstraints(minHeight: 72),
      margin: const .only(top: WsMetrics.space2),
      padding: const .all(WsMetrics.space4),
      alignment: .center,
      decoration: roundedBox(ws.subtle),
      child: Wrap(
        alignment: .center,
        crossAxisAlignment: .center,
        spacing: WsMetrics.space3,
        runSpacing: WsMetrics.space2,
        children: [
          Text(text, textAlign: .center, style: compactStyle(ws.textMuted)),
          ?action,
        ],
      ),
    );
  }
}
