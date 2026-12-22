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
  TargetPlatform.iOS || TargetPlatform.android => true,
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
        child: GestureDetector(
          key: const Key('table note'),
          behavior: HitTestBehavior.opaque,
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
              overflow: TextOverflow.ellipsis,
              style: smallStyle(ws.textFaint),
            ),
          ),
        ),
      ),
    );
  }
}

class SetupControl extends StatelessWidget {
  const SetupControl({
    super.key,
    required this.icon,
    required this.label,
    required this.value,
    required this.onTap,
    this.disabledReason,
  });

  final IconData icon;
  final String label;
  final String? value;
  final VoidCallback? onTap;
  final String? disabledReason;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final value = this.value;
    final control = Semantics(
      button: true,
      enabled: onTap != null,
      label: value == null ? label : '$label: $value',
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: ExcludeSemantics(
          child: Container(
            height: 26,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
            decoration: roundedBox(value == null ? null : ws.accentSubtle),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(
                  icon,
                  size: 14,
                  color: value == null ? ws.textMuted : ws.accent,
                ),
                const SizedBox(width: WsMetrics.space2),
                Text(
                  value == null ? label : '$label:',
                  style: compactStyle(ws.textMuted),
                ),
                if (value != null) ...[
                  const SizedBox(width: WsMetrics.space1),
                  Flexible(
                    child: Text(
                      value,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: compactStyle(ws.text),
                    ),
                  ),
                ],
              ],
            ),
          ),
        ),
      ),
    );
    final reason = disabledReason;
    return onTap == null && reason != null
        ? Tooltip(message: reason, child: control)
        : control;
  }
}

class MoreMenu extends StatefulWidget {
  const MoreMenu({
    super.key,
    required this.items,
    this.plain = const [],
    this.visible = true,
  });

  final List<(IconData, String, VoidCallback)> plain;
  final List<(IconData, String, VoidCallback)> items;
  final bool visible;

  @override
  State<MoreMenu> createState() => _MoreMenuState();
}

class _MoreMenuState extends State<MoreMenu> {
  final _menu = OverlayPortalController();

  void _close() {
    if (mounted && _menu.isShowing) setState(_menu.hide);
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    void run(VoidCallback onTap) {
      _close();
      onTap();
    }

    final entries = <MenuEntry>[
      for (final (icon, label, onTap) in widget.plain)
        MenuRow(icon: icon, label: label, onTap: () => run(onTap)),
      if (widget.plain.isNotEmpty && widget.items.isNotEmpty)
        const MenuDivider(),
      for (final (icon, label, onTap) in widget.items)
        MenuRow(
          icon: icon,
          label: label,
          danger: true,
          onTap: () => run(onTap),
        ),
    ];
    return Opacity(
      opacity: widget.visible || _menu.isShowing ? 1 : 0,
      alwaysIncludeSemantics: true,
      child: MenuButton<void>(
        controller: _menu,
        end: true,
        icon: LucideIcons.ellipsis,
        tooltip: 'More actions',
        width: 220,
        entries: (_) => entries,
        onOpen: _changed,
        onClose: _changed,
      ),
    );
  }
}

enum LastView { view, table }

class LastViewDialog extends StatelessWidget {
  const LastViewDialog({
    super.key,
    required this.name,
    required this.rows,
    required this.dependents,
  });

  final String name;
  final int rows;
  final List<BridgeDependent> dependents;

  @override
  Widget build(BuildContext context) {
    final named = titled(name);
    return ActionDialog(
      title: 'Delete the last View of “$named”?',
      actions: [
        DangerButton(
          label: 'Delete View',
          onPressed: () => Navigator.of(context).pop(LastView.view),
        ),
        SecondaryButton(
          label: 'Delete Table too',
          color: context.ws.danger,
          onPressed: () => Navigator.of(context).pop(LastView.table),
        ),
      ],
      children: [
        Text(
          'The Table and its ${rowCount(rows)} stay in Tables, unless you '
          'delete them too.',
          style: DangerDialog.text(context),
        ),
        if (dependents.isNotEmpty) DependentsList(dependents),
      ],
    );
  }
}

class DependentsList extends StatelessWidget {
  const DependentsList(
    this.dependents, {
    super.key,
    this.deleting = 'the Table',
  });

  final List<BridgeDependent> dependents;
  final String deleting;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Padding(
        padding: const EdgeInsets.only(top: WsMetrics.space3),
        child: Text(
          'Deleting $deleting also removes or changes:',
          style: DangerDialog.text(context),
        ),
      ),
      for (final dependent in dependents)
        Padding(
          padding: const EdgeInsets.only(top: WsMetrics.space1),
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
      BridgeDependentKind.chart => 'Chart “$name”, shows no data',
      BridgeDependentKind.view => 'View “$name”, loses its rows',
      BridgeDependentKind.calculation => 'Calculation “$name”, shows an error',
      BridgeDependentKind.ownAutomation => 'Automation “$name”, deleted',
      BridgeDependentKind.workspaceAutomation =>
        'Automation “$name”, turned off, needs attention',
    };
  }
}

String rowCount(int rows) => '$rows ${rows == 1 ? 'row' : 'rows'}';

class ClosedTablesNote extends StatelessWidget {
  const ClosedTablesNote({super.key});

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      margin: const EdgeInsets.only(bottom: WsMetrics.space2),
      padding: const EdgeInsets.symmetric(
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

class TablePlaceholder extends StatelessWidget {
  const TablePlaceholder(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      constraints: const BoxConstraints(minHeight: 72),
      margin: const EdgeInsets.only(top: WsMetrics.space2),
      padding: const EdgeInsets.all(WsMetrics.space4),
      alignment: Alignment.center,
      decoration: roundedBox(ws.subtle),
      child: Text(
        text,
        textAlign: TextAlign.center,
        style: compactStyle(ws.textMuted),
      ),
    );
  }
}
