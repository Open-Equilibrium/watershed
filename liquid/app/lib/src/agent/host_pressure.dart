import 'dart:async';

import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/host_notices.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_pressure_text.dart';
import 'side_row.dart';

class HostPressureRow extends StatefulWidget {
  const HostPressureRow({super.key, required this.state, required this.onShow});

  final SessionState state;
  final VoidCallback onShow;

  @override
  State<HostPressureRow> createState() => _HostPressureRowState();
}

class _HostPressureRowState extends State<HostPressureRow> {
  final _menu = OverlayPortalController();
  Timer? _due;

  @override
  void dispose() {
    _due?.cancel();
    super.dispose();
  }

  List<StrainedHost> _strained() {
    final state = widget.state;
    final now = state.clock().millisecondsSinceEpoch;
    return [
      for (final MapEntry(key: address, value: pressure)
          in state.hostNotices.pressures.value.entries)
        if (state.environmentOf(address) case final environment?)
          if (shownWarnings(
                environment,
                pressure,
                state.sidebar.value.hiddenPressure,
                now,
              )
              case final warnings when warnings.isNotEmpty)
            (
              address: address,
              environment: environment,
              name: state.hostNameOf(address),
              pressure: pressure,
              warnings: warnings,
            ),
    ];
  }

  void _wakeWhenDue() {
    _due?.cancel();
    final now = widget.state.clock();
    final due = [
      for (final hide in widget.state.sidebar.value.hiddenPressure)
        if (hide.until case final until?
            when until > now.millisecondsSinceEpoch)
          until,
    ]..sort();
    _due = due.isEmpty
        ? null
        : Timer(
            Duration(milliseconds: due.first - now.millisecondsSinceEpoch),
            () => setState(() {}),
          );
  }

  void _hide(PressureHideFor choice) {
    final sidebar = widget.state.sidebar;
    unawaited(
      sidebar.hidePressure(
        hidePressure(
          sidebar.value.hiddenPressure,
          _strained(),
          choice,
          widget.state.clock(),
        ),
      ),
    );
  }

  Future<void> _open(HostThread listed) async {
    _menu.hide();
    if (await widget.state.openListed(listed)) widget.onShow();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      widget.state.hostNotices.pressures,
      widget.state.sidebar,
    ]),
    builder: (context, _) {
      _wakeWhenDue();
      final strained = _strained();
      if (strained.isEmpty) return const SizedBox.shrink();
      final ws = context.ws;
      final title = pressureSummary(strained);
      return MenuButton<PressureHideFor>(
        above: true,
        controller: _menu,
        width: 280,
        listenable: Listenable.merge([
          widget.state.hostNotices.pressures,
          widget.state.recent,
        ]),
        trigger: (open) => Tooltip(
          message: title,
          child: SideLine(
            key: const Key('host-pressure'),
            onTap: open!,
            children: [
              Icon(
                LucideIcons.triangleAlert,
                size: WsMetrics.iconSm,
                color: ws.warning,
              ),
              const SizedBox(width: sideInset),
              Expanded(
                child: Text(
                  title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: ws.warning),
                ),
              ),
            ],
          ),
        ),
        entries: (choose) {
          final strained = _strained();
          return [
            MenuWidget(_details(ws, strained)),
            const MenuDivider(),
            const MenuHeading('Dismiss notice'),
            if (canHideUntilClear(strained))
              MenuRow(
                label: 'Until it clears',
                icon: LucideIcons.checkCircle,
                onTap: () => choose(PressureHideFor.untilClear),
              ),
            MenuRow(
              label: 'For 1 hour',
              icon: LucideIcons.clock,
              onTap: () => choose(PressureHideFor.hour),
            ),
            MenuRow(
              label: 'Until tomorrow',
              icon: LucideIcons.calendarClock,
              onTap: () => choose(PressureHideFor.tomorrow),
            ),
          ];
        },
        onSelected: _hide,
      );
    },
  );

  Widget _details(WsPalette ws, List<StrainedHost> strained) => Padding(
    padding: const EdgeInsets.symmetric(
      horizontal: WsMetrics.space3,
      vertical: WsMetrics.space2,
    ),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      spacing: WsMetrics.space3,
      children: strained.length == 1
          ? [
              for (final BridgePressureWarning(:kind)
                  in strained.single.warnings)
                _explained(
                  ws,
                  kind,
                  strained.single.name,
                  strained.single.pressure,
                ),
              ..._agents(ws, strained.single),
            ]
          : _machines(ws, strained),
    ),
  );

  List<Widget> _machines(WsPalette ws, List<StrainedHost> strained) {
    final kinds = [
      for (final kind in BridgePressureKind.values)
        if (strained.any(
          (host) => host.warnings.any((warning) => warning.kind == kind),
        ))
          kind,
    ];
    final muted = smallStyle(ws.textMuted);
    return [
      for (final kind in kinds) _explained(ws, kind, null, null),
      for (final host in strained) ...[
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(host.name, style: uiStyle(ws.text, WsMetrics.fwMedium)),
            if (kinds.length > 1)
              Text(
                [
                  for (final warning in host.warnings)
                    pressureTitle(warning.kind, null),
                ].join(' · '),
                style: muted,
              ),
            if (host.warnings.any(
              (warning) => warning.kind == BridgePressureKind.memory,
            ))
              if (macMemoryText(host.pressure) case final text?)
                Text(text, style: muted),
          ],
        ),
        ..._agents(ws, host),
      ],
    ];
  }

  Widget _explained(
    WsPalette ws,
    BridgePressureKind kind,
    String? name,
    BridgeHostPressure? pressure,
  ) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(
        pressureTitle(kind, name),
        style: uiStyle(ws.text, WsMetrics.fwMedium),
      ),
      Text(
        pressureExplanation(kind, pressure),
        style: smallStyle(ws.textMuted),
      ),
    ],
  );

  List<Widget> _agents(WsPalette ws, StrainedHost host) => [
    for (final agent in host.pressure.agents)
      Row(
        spacing: WsMetrics.space2,
        children: [
          Expanded(child: _agentName(ws, host, agent)),
          Text(
            pressureUsage(agent, byCpu: host.pressure.byCpu),
            style: smallStyle(ws.textMuted),
          ),
        ],
      ),
  ];

  Widget _agentName(
    WsPalette ws,
    StrainedHost host,
    BridgePressureAgent agent,
  ) {
    Text named(String name, Color color) => Text(
      name,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: smallStyle(color),
    );
    final thread = agent.threadId;
    if (thread == null) return named('${agent.agent} (shared)', ws.text);
    final state = widget.state;
    final listed = state.listedThread(thread, state.hostOf(host.address));
    if (listed == null) return named(agent.agent, ws.text);
    return InkWell(
      onTap: () => unawaited(_open(listed)),
      child: named(listed.thread.title, ws.accent),
    );
  }
}

String? threadPressure(SessionState state, HostThread listed) => culpritNote(
  state.hostNotices.pressures.value[listed.address],
  listed.thread.id,
);

class HostPressureMark extends StatelessWidget {
  const HostPressureMark({
    super.key,
    required this.state,
    required this.listed,
  });

  final SessionState state;
  final HostThread listed;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: state.hostNotices.pressures,
    builder: (context, _, _) => switch (threadPressure(state, listed)) {
      final note? => Tooltip(
        message: note,
        child: Icon(
          LucideIcons.triangleAlert,
          size: WsMetrics.iconSm,
          color: context.ws.warning,
        ),
      ),
      null => const SizedBox.shrink(),
    },
  );
}
