import 'dart:async';

import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/host_notices.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/confirm_danger.dart';
import 'host_pressure_text.dart';
import 'side_row.dart';

class HostPressureRow extends StatefulWidget {
  const HostPressureRow({
    super.key,
    required this.state,
    required this.onShow,
    this.onMove,
  });

  final SessionState state;
  final VoidCallback onShow;
  final ValueChanged<HostThread>? onMove;

  @override
  State<HostPressureRow> createState() => _HostPressureRowState();
}

class _HostPressureRowState extends State<HostPressureRow> {
  final _menu = OverlayPortalController();
  final _stopping = ValueNotifier<Set<String>>(const {});
  Timer? _due;

  @override
  void dispose() {
    _due?.cancel();
    _stopping.dispose();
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

  Future<void> _forceStop(StrainedHost host, String thread, String name) async {
    _menu.hide();
    final sure = await confirmDanger(
      context,
      title: 'Force stop “$name”?',
      action: 'Force stop',
      text:
          'Force stop kills the processes of its agent and ends the turn '
          'that runs. The thread stays.',
    );
    if (!sure || !mounted || _stopping.value.contains(thread)) return;
    _stopping.value = {..._stopping.value, thread};
    await widget.state.forceStop(host.address, host.environment, thread);
    if (mounted) _stopping.value = {..._stopping.value}..remove(thread);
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
        width: 340,
        listenable: Listenable.merge([
          widget.state.hostNotices.pressures,
          widget.state.recent,
          _stopping,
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
    for (final agent in host.pressure.agents) _agent(ws, host, agent),
  ];

  Widget _agent(WsPalette ws, StrainedHost host, BridgePressureAgent agent) {
    final BridgePressureAgent(threadId: thread, agent: kind) = agent;
    final state = widget.state;
    final listed = thread == null
        ? null
        : state.listedThread(
            thread,
            state.hostOf(host.address, host.environment),
          );
    final name =
        listed?.thread.title ?? (thread == null ? '$kind (shared)' : kind);
    final stopping = _stopping.value.contains(thread);
    return Row(
      spacing: WsMetrics.space2,
      children: [
        Expanded(
          child: _link(
            name,
            listed == null ? ws.text : ws.accent,
            listed == null ? null : () => unawaited(_open(listed)),
          ),
        ),
        Text(
          pressureUsage(agent, byCpu: host.pressure.byCpu),
          style: smallStyle(ws.textMuted),
        ),
        if (listed != null && !listed.thread.running && !listed.thread.archived)
          if (widget.onMove case final onMove?)
            _link('Move', ws.accent, () {
              _menu.hide();
              onMove(listed);
            }),
        if (thread != null)
          _link(
            stopping ? 'Force stopping...' : 'Force stop',
            stopping ? ws.textMuted : ws.danger,
            stopping ? null : () => unawaited(_forceStop(host, thread, name)),
          ),
      ],
    );
  }

  Widget _link(String label, Color color, VoidCallback? onTap) {
    final text = Text(
      label,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: smallStyle(color),
    );
    return onTap == null ? text : InkWell(onTap: onTap, child: text);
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
