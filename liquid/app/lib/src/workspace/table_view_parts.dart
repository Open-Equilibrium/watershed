import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'explorer.dart' show untitled;

bool get touchFirst => switch (defaultTargetPlatform) {
  TargetPlatform.iOS || TargetPlatform.android => true,
  _ => false,
};

class TableNote extends StatelessWidget {
  const TableNote({super.key, required this.name, required this.onOpen});

  final String name;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      link: true,
      label: 'Open the Table ${name.isEmpty ? untitled : name}',
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        child: GestureDetector(
          key: const Key('table note'),
          behavior: HitTestBehavior.opaque,
          onTap: onOpen,
          child: ExcludeSemantics(
            child: Text.rich(
              TextSpan(
                text: 'Table: ',
                children: [
                  TextSpan(
                    text: name.isEmpty ? untitled : name,
                    style: TextStyle(color: ws.textMuted),
                  ),
                ],
              ),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textFaint,
              ),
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
            decoration: BoxDecoration(
              color: value == null ? null : ws.accentSubtle,
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
            ),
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
                  style: TextStyle(
                    fontSize: WsMetrics.fsCompact,
                    color: ws.textMuted,
                  ),
                ),
                if (value != null) ...[
                  const SizedBox(width: WsMetrics.space1),
                  Flexible(
                    child: Text(
                      value,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: WsMetrics.fsCompact,
                        color: ws.text,
                      ),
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
    final named = name.isEmpty ? untitled : name;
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
  const DependentsList(this.dependents, {super.key});

  final List<BridgeDependent> dependents;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Padding(
        padding: const EdgeInsets.only(top: WsMetrics.space3),
        child: Text(
          'Deleting the Table also removes or changes:',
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
    final name = dependent.name.isEmpty ? untitled : dependent.name;
    return switch (dependent.kind) {
      BridgeDependentKind.chart => 'Chart “$name”, shows no data',
      BridgeDependentKind.calculation => 'Calculation “$name”, shows an error',
      BridgeDependentKind.ownAutomation => 'Automation “$name”, deleted',
      BridgeDependentKind.workspaceAutomation =>
        'Automation “$name”, turned off, needs attention',
    };
  }
}

String rowCount(int rows) => '$rows ${rows == 1 ? 'row' : 'rows'}';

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
      decoration: BoxDecoration(
        color: ws.subtle,
        borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
      ),
      child: Text(
        text,
        textAlign: TextAlign.center,
        style: TextStyle(fontSize: WsMetrics.fsCompact, color: ws.textMuted),
      ),
    );
  }
}
