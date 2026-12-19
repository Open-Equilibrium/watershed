import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/machine_icon.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class FirstOpenHost {
  const FirstOpenHost({
    required this.name,
    required this.icon,
    this.usedForThreads = false,
    this.instructions = 0,
    this.skills = 0,
    this.mcpServers = 0,
    this.differs = 0,
    this.offlineSince,
    this.onTakeOver,
  });

  final String name;
  final String icon;
  final bool usedForThreads;
  final int instructions;
  final int skills;
  final int mcpServers;
  final int differs;
  final String? offlineSince;
  final VoidCallback? onTakeOver;
}

String _count(int n, String one, String many) => '$n ${n == 1 ? one : many}';

String _names(List<String> names) => switch (names) {
  [] => '',
  [final one] => one,
  [...final rest, final last] => '${rest.join(', ')} and $last',
};

class FirstOpenScreen extends StatelessWidget {
  const FirstOpenScreen({
    super.key,
    required this.workspace,
    required this.hosts,
  });

  final String workspace;
  final List<FirstOpenHost> hosts;

  String get _primary =>
      hosts.where((host) => host.usedForThreads).firstOrNull?.name ??
      hosts.firstOrNull?.name ??
      '';

  Widget _host(BuildContext context, FirstOpenHost host) {
    final ws = context.ws;
    final small = TextStyle(
      fontSize: WsMetrics.fsCompact,
      height: WsMetrics.lhCompact / WsMetrics.fsCompact,
      color: ws.textMuted,
    );
    final status = switch (host.offlineSince) {
      final since? => TextSpan(
        text: 'Offline since $since · compared when it is back',
      ),
      null => TextSpan(
        children: [
          TextSpan(
            text: [
              if (host.usedForThreads) 'Used for threads',
              _count(host.instructions, 'instruction', 'instructions'),
              _count(host.skills, 'skill', 'skills'),
              _count(host.mcpServers, 'MCP server', 'MCP servers'),
            ].join(' · '),
          ),
          if (host.differs > 0)
            TextSpan(
              text: ' · differs from $_primary in ${host.differs}',
              style: TextStyle(color: ws.warning),
            ),
        ],
      ),
    };
    final take = host.onTakeOver;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          MachineIcon(host.icon, name: host.name),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  host.name,
                  style: TextStyle(
                    color: ws.text,
                    fontWeight: WsMetrics.fwMedium,
                  ),
                ),
                Text.rich(status, style: small),
              ],
            ),
          ),
          if (take != null)
            host.usedForThreads
                ? PrimaryButton(label: 'Take over', onPressed: take)
                : SecondaryButton(label: 'Take over', onPressed: take),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final faint = TextStyle(
      fontSize: WsMetrics.fsCompact,
      height: WsMetrics.lhCompact / WsMetrics.fsCompact,
      color: ws.textFaint,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Container(
          height: WsMetrics.rowHeader,
          padding: const EdgeInsetsDirectional.only(start: WsMetrics.space6),
          alignment: AlignmentDirectional.centerStart,
          child: Text(
            'Capabilities',
            style: TextStyle(
              fontSize: WsMetrics.fsCompact,
              color: ws.text,
              fontWeight: WsMetrics.fwMedium,
            ),
          ),
        ),
        Expanded(
          child: SingleChildScrollView(
            padding: const EdgeInsets.fromLTRB(40, 6, 40, WsMetrics.space8),
            child: Align(
              alignment: Alignment.topCenter,
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: readingWidth),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  spacing: WsMetrics.space3,
                  children: [
                    Text(
                      'Capabilities',
                      style: Theme.of(context).textTheme.displaySmall,
                    ),
                    Text(
                      '$workspace · followed by '
                      '${_names([for (final host in hosts) host.name])}',
                      style: faint,
                    ),
                    Text(
                      'Your agent hosts already have instructions, skills and '
                      'MCP servers, and they differ. Take over one host’s '
                      'configuration to edit it here. What another host has '
                      'differently then shows as “Differs” on its item. Until '
                      'you take one over, nothing on any host changes.',
                      style: TextStyle(color: ws.text),
                    ),
                    Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: WsMetrics.space4,
                        vertical: WsMetrics.space2,
                      ),
                      decoration: BoxDecoration(
                        border: Border.all(color: ws.border),
                        borderRadius: BorderRadius.circular(WsMetrics.radius),
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          for (final host in hosts) _host(context, host),
                        ],
                      ),
                    ),
                    Text(
                      'Liquid’s own skills are already here and are not '
                      'counted.',
                      style: faint,
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}
