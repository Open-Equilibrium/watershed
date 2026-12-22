import 'dart:async';

import 'package:flutter/material.dart';

import '../agent_hosts/agent_hosts.dart' show messageOf;
import '../controls.dart';
import '../theme/machine_icon.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'sync.dart';

class FirstOpenScreen extends StatelessWidget {
  const FirstOpenScreen({
    super.key,
    required this.page,
    this.machineOf,
    this.notice,
  });

  final FirstOpen page;
  final String Function(String? address)? machineOf;
  final void Function(String text)? notice;

  Future<void> _takeOver(FirstOpenHost host) async {
    try {
      await host.takeOver!();
    } on Object catch (error) {
      notice?.call(
        'Could not take over ${host.name}’s configuration. ${messageOf(error)}',
      );
    }
  }

  Future<void> _startEmpty(Future<void> Function() start) async {
    try {
      await start();
    } on Object catch (error) {
      notice?.call('Could not start empty. ${messageOf(error)}');
    }
  }

  Widget _host(BuildContext context, FirstOpenHost host) {
    final ws = context.ws;
    final small = TextStyle(
      fontSize: WsMetrics.fsCompact,
      height: WsMetrics.lhCompact / WsMetrics.fsCompact,
      color: ws.textMuted,
    );
    final differs = host.differs ?? 0;
    final status = host.offlineSince != null || differs == 0
        ? TextSpan(text: host.summary)
        : TextSpan(
            children: [
              TextSpan(
                text: [
                  if (host.threads) 'Used for threads',
                  ...countParts(host.counts!),
                ].join(' · '),
              ),
              TextSpan(
                text: ' · differs from ${host.differsFrom} in $differs',
                style: TextStyle(color: ws.warning),
              ),
            ],
          );
    final take = host.takeOver == null
        ? null
        : () => unawaited(_takeOver(host));
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          MachineIcon(
            machineOf?.call(host.address) ?? 'server',
            name: host.name,
          ),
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
                if (host.setsWarning case final warning?)
                  Text(warning, style: small.copyWith(color: ws.warning)),
              ],
            ),
          ),
          if (take != null)
            host.primary
                ? PrimaryButton(
                    label: 'Take over',
                    semanticsLabel: 'Take over from ${host.name}',
                    onPressed: take,
                  )
                : SecondaryButton(
                    label: 'Take over',
                    semanticsLabel: 'Take over from ${host.name}',
                    onPressed: take,
                  ),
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
                      '${page.area} · followed by ${listed(page.followers)}',
                      style: faint,
                    ),
                    Text(
                      [
                        'Your agent hosts already have instructions, skills '
                            'and MCP servers${page.differ ? ', and they differ' : ''}.',
                        'Take over one host’s configuration to edit it here.',
                        if (page.differ)
                          'What another host has differently then shows as '
                              '“Differs” on its item.',
                        'Until you choose, nothing on any host changes.',
                      ].join(' '),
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
                          for (final host in page.hosts) _host(context, host),
                        ],
                      ),
                    ),
                    if (page.startEmpty case final start?)
                      Row(
                        spacing: WsMetrics.space3,
                        children: [
                          Expanded(
                            child: Text(
                              'Or start with nothing here. What your agent '
                              'hosts have stays on them, but their threads get '
                              'no Skills or MCP servers until a capability set '
                              'names them.',
                              style: TextStyle(color: ws.text),
                            ),
                          ),
                          SecondaryButton(
                            label: 'Start empty',
                            onPressed: () => unawaited(_startEmpty(start)),
                          ),
                        ],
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
