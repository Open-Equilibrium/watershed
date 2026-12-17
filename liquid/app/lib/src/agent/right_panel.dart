import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

enum RightTab {
  browser('Browser'),
  terminal('Terminal'),
  files('Files'),
  diff('Diff'),
  pullRequest('Pull request'),
  server('Browser');

  const RightTab(this.label);

  final String label;

  bool get needsGit => this == diff || this == pullRequest;
}

RightTab shownRightTab(RightTab tab, {required bool git}) =>
    git || !tab.needsGit ? tab : RightTab.files;

class RightPanel extends StatelessWidget {
  const RightPanel({
    super.key,
    required this.tab,
    required this.git,
    required this.onTab,
    required this.child,
    this.servers = const [],
    this.server,
    this.onServer,
    this.onCloseServer,
  });

  final RightTab tab;
  final bool git;
  final ValueChanged<RightTab> onTab;
  final Widget child;
  final List<({String id, String title})> servers;
  final String? server;
  final ValueChanged<String>? onServer;
  final ValueChanged<String>? onCloseServer;

  Widget _tab(
    BuildContext context, {
    required Key key,
    required String label,
    required bool selected,
    required VoidCallback onTap,
    VoidCallback? onClose,
  }) {
    final ws = context.ws;
    return Semantics(
      selected: selected,
      inMutuallyExclusiveGroup: true,
      child: InkWell(
        key: key,
        onTap: onTap,
        child: Container(
          padding: EdgeInsets.only(
            left: WsMetrics.space4,
            right: onClose == null ? WsMetrics.space4 : WsMetrics.space1,
          ),
          alignment: Alignment.center,
          decoration: BoxDecoration(
            border: Border(
              bottom: BorderSide(
                color: selected ? ws.accent : Colors.transparent,
                width: 2,
              ),
            ),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 160),
                child: Text(
                  label,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    color: selected ? ws.text : ws.textMuted,
                    fontWeight: WsMetrics.fwMedium,
                  ),
                ),
              ),
              if (onClose != null)
                LiquidIconButton(
                  icon: LucideIcons.x,
                  tooltip: 'Close $label',
                  onPressed: onClose,
                ),
            ],
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Container(
          height: 38,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
          decoration: BoxDecoration(
            border: Border(bottom: BorderSide(color: ws.border)),
          ),
          child: SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: Row(
              children: [
                for (final value in RightTab.values) ...[
                  if (value != RightTab.server && (git || !value.needsGit))
                    _tab(
                      context,
                      key: Key('right panel tab ${value.label}'),
                      label: value.label,
                      selected: value == tab,
                      onTap: () => onTab(value),
                    ),
                  if (value == RightTab.browser)
                    for (final entry in servers)
                      _tab(
                        context,
                        key: Key('right panel server ${entry.id}'),
                        label: entry.title,
                        selected: tab == RightTab.server && server == entry.id,
                        onTap: () => onServer?.call(entry.id),
                        onClose: onCloseServer == null
                            ? null
                            : () => onCloseServer!(entry.id),
                      ),
                ],
              ],
            ),
          ),
        ),
        Expanded(child: child),
      ],
    );
  }
}
