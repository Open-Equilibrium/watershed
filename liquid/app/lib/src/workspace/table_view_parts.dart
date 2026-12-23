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

class const TableNote({
  super.key,
  required final String name,
  required final VoidCallback onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      link: true,
      label: 'Open the Table ${titled(name)}',
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        child: GestureDetector(
          key: const Key('table note'),
          behavior: .opaque,
          onTap: onOpen,
          child: ExcludeSemantics(
            child: Text.rich(
              TextSpan(
                text: 'Table: ',
                children: [
                  TextSpan(
                    text: titled(name),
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
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final value = this.value;
    final control = Semantics(
      button: true,
      enabled: onTap != null,
      label: value == null ? label : '$label: $value',
      child: GestureDetector(
        behavior: .opaque,
        onTap: onTap,
        child: ExcludeSemantics(
          child: Container(
            height: 26,
            padding: const .symmetric(horizontal: WsMetrics.space3),
            decoration: roundedBox(value == null ? null : ws.accentSubtle),
            child: Row(
              mainAxisSize: .min,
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
                      overflow: .ellipsis,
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

class const MoreMenu({
  super.key,
  required final List<(IconData, String, VoidCallback)> items,
  final List<(IconData, String, VoidCallback)> plain = const [],
  final bool visible = true,
  final double width = 220,
}) extends StatefulWidget {
  @override
  State<MoreMenu> createState() => _MoreMenuState();
}

class _MoreMenuState() extends State<MoreMenu> {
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
        width: widget.width,
        entries: (_) => entries,
        onOpen: _changed,
        onClose: _changed,
      ),
    );
  }
}

enum LastView() {
  view,
  table,
}

class const LastViewDialog({
  super.key,
  required final String name,
  required final int rows,
  required final List<BridgeDependent> dependents,
}) extends StatelessWidget {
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

class const DependentsList(
  final List<BridgeDependent> dependents, {
  super.key,
  final String deleting = 'the Table',
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .start,
    children: [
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
      .chart => 'Chart “$name”, shows no data',
      .calculation => 'Calculation “$name”, shows an error',
      .ownAutomation => 'Automation “$name”, deleted',
      .workspaceAutomation => 'Automation “$name”, turned off, needs attention',
    };
  }
}

String rowCount(int rows) => '$rows ${rows == 1 ? 'row' : 'rows'}';

class const TablePlaceholder(final String text, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      constraints: const BoxConstraints(minHeight: 72),
      margin: const .only(top: WsMetrics.space2),
      padding: const .all(WsMetrics.space4),
      alignment: .center,
      decoration: roundedBox(ws.subtle),
      child: Text(text, textAlign: .center, style: compactStyle(ws.textMuted)),
    );
  }
}
