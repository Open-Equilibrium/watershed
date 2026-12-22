import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/timeline.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'ticking.dart';

const _tailLines = 4;
const _indent = WsMetrics.iconMd + WsMetrics.space3;
const _popoverWidth = 440.0;

BridgeSetupStage? _stageOf(
  BridgeWorktreeSetup setup,
  BridgeSetupStageKind kind,
) => setup.stages.where((stage) => stage.kind == kind).firstOrNull;

bool _runs(BridgeWorktreeSetup setup) =>
    setup.phase == BridgeSetupPhase.running;

bool setupHoldsAgent(BridgeWorktreeSetup? setup) =>
    setup != null && _runs(setup) && !setup.handedOff;

String setupTitle(BridgeWorktreeSetup setup) => switch (setup.phase) {
  BridgeSetupPhase.running => 'Setting up worktree…',
  BridgeSetupPhase.done
      when setup.stages.any(
        (stage) => stage.status == BridgeSetupStatus.failed,
      ) =>
    'Worktree ready, setup script failed',
  BridgeSetupPhase.done => 'Worktree ready',
  BridgeSetupPhase.failed => 'Worktree setup failed',
  BridgeSetupPhase.cancelled => 'Worktree setup cancelled',
};

String _stageName(BridgeSetupStageKind kind) => switch (kind) {
  BridgeSetupStageKind.checkProject => 'Check project and base branch',
  BridgeSetupStageKind.fetch => 'Fetch base branch',
  BridgeSetupStageKind.checkout => 'Check out files',
  BridgeSetupStageKind.submodules => 'Init submodules',
  BridgeSetupStageKind.script => 'Run setup script',
  BridgeSetupStageKind.agent => 'Start agent',
};

IconData _stageIcon(BridgeSetupStatus status) => switch (status) {
  BridgeSetupStatus.pending => LucideIcons.circle,
  BridgeSetupStatus.running => LucideIcons.loader,
  BridgeSetupStatus.done => LucideIcons.check,
  BridgeSetupStatus.skipped => LucideIcons.minus,
  BridgeSetupStatus.warning => LucideIcons.circleAlert,
  BridgeSetupStatus.failed => LucideIcons.x,
};

Color _stageColor(WsPalette ws, BridgeSetupStatus status) => switch (status) {
  BridgeSetupStatus.failed => ws.danger,
  BridgeSetupStatus.warning => ws.warning,
  BridgeSetupStatus.pending => ws.textDisabled,
  _ => ws.textMuted,
};

String? _trailing(BridgeSetupStage stage) => switch (stage.status) {
  BridgeSetupStatus.pending => null,
  BridgeSetupStatus.skipped => stage.detail ?? 'skipped',
  BridgeSetupStatus.running
      when stage.kind == BridgeSetupStageKind.checkout &&
          stage.percent != null =>
    '${stage.percent}%',
  _ => stage.detail,
};

class WorktreeSetupCard extends StatefulWidget {
  const WorktreeSetupCard({
    super.key,
    required this.setup,
    this.root,
    this.onCancel,
    this.onOpenTerminal,
  });

  final BridgeWorktreeSetup setup;
  final String? root;
  final VoidCallback? onCancel;
  final ValueChanged<String>? onOpenTerminal;

  @override
  State<WorktreeSetupCard> createState() => _WorktreeSetupCardState();
}

class _WorktreeSetupCardState extends State<WorktreeSetupCard> {
  var _details = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final setup = widget.setup;
    final running = _runs(setup);
    final checking =
        _stageOf(setup, BridgeSetupStageKind.checkProject)?.status ==
        BridgeSetupStatus.running;
    final script = _stageOf(setup, BridgeSetupStageKind.script);
    final terminal =
        script == null || script.status == BridgeSetupStatus.pending
        ? null
        : setup.script?.terminal;
    final failed =
        setup.phase == BridgeSetupPhase.failed ||
        setup.phase == BridgeSetupPhase.cancelled ||
        script?.status == BridgeSetupStatus.failed;
    return Semantics(
      container: true,
      label: 'Worktree setup',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (setup.handedOff && !running)
            _SetupRow(
              status: failed
                  ? BridgeSetupStatus.failed
                  : BridgeSetupStatus.done,
              label: setupTitle(setup),
              startedMs: setup.startedMs,
              endedMs: setup.endedMs,
              live: false,
            )
          else ...[
            if (!running && setup.phase != BridgeSetupPhase.done)
              _SetupRow(
                label: setupTitle(setup),
                color: setup.phase == BridgeSetupPhase.failed
                    ? ws.danger
                    : ws.textMuted,
                startedMs: setup.startedMs,
                endedMs: setup.endedMs,
                live: false,
              ),
            for (final stage in setup.stages) ...[
              _SetupRow(
                status: stage.status,
                label: stage.kind == BridgeSetupStageKind.script
                    ? setup.script?.name ?? _stageName(stage.kind)
                    : _stageName(stage.kind),
                trailing: _trailing(stage),
                startedMs:
                    stage.status == BridgeSetupStatus.skipped ||
                        stage.status == BridgeSetupStatus.pending
                    ? null
                    : stage.startedMs,
                endedMs: stage.endedMs ?? setup.endedMs,
                live: running,
              ),
              if (stage.kind == BridgeSetupStageKind.script &&
                  (stage.status == BridgeSetupStatus.failed ||
                      stage.status == BridgeSetupStatus.running &&
                          stage.tail.isNotEmpty))
                _Tail(
                  lines: stage.tail,
                  failed: stage.status == BridgeSetupStatus.failed,
                ),
            ],
          ],
          if (setup.error case final error?
              when setup.phase == BridgeSetupPhase.failed)
            Padding(
              padding: const EdgeInsets.only(left: _indent),
              child: SelectableText(error, style: smallStyle(ws.textMuted)),
            ),
          Padding(
            padding: const EdgeInsets.only(left: _indent - buttonPadding),
            child: Wrap(
              children: [
                Semantics(
                  expanded: _details,
                  child: GhostButton(
                    label: 'Details',
                    icon: _details
                        ? LucideIcons.chevronDown
                        : LucideIcons.chevronRight,
                    focusable: true,
                    onPressed: () => setState(() => _details = !_details),
                  ),
                ),
                if (widget.onOpenTerminal case final open?
                    when terminal != null)
                  GhostButton(
                    label: 'Open terminal',
                    icon: LucideIcons.terminal,
                    focusable: true,
                    onPressed: () => open(terminal),
                  ),
                if (widget.onCancel case final cancel?
                    when running && !checking)
                  GhostButton(
                    label: 'Cancel',
                    icon: LucideIcons.x,
                    focusable: true,
                    onPressed: cancel,
                  ),
              ],
            ),
          ),
          if (_details)
            Padding(
              padding: const EdgeInsets.only(left: _indent),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  for (final (name, value) in [
                    ('Project', checking ? widget.root : null),
                    ('Branch', setup.branch),
                    ('Base', setup.base),
                    ('Path', setup.worktree),
                    ('Setup', setup.script?.command),
                  ])
                    if (value != null) _Detail(name, value),
                ],
              ),
            ),
        ],
      ),
    );
  }
}

class _SetupRow extends StatelessWidget {
  const _SetupRow({
    required this.label,
    required this.live,
    this.status,
    this.color,
    this.trailing,
    this.startedMs,
    this.endedMs,
  });

  final String label;
  final bool live;
  final BridgeSetupStatus? status;
  final Color? color;
  final String? trailing;
  final int? startedMs;
  final int? endedMs;

  String? get _elapsed {
    final started = startedMs;
    final ended = endedMs;
    if (started == null) return null;
    if (ended != null) return formatElapsed(math.max(0, ended - started));
    return live
        ? formatWorkingDuration(DateTime.now().millisecondsSinceEpoch - started)
        : null;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted)
        .copyWith(fontFeatures: const [FontFeature.tabularFigures()]);
    return SizedBox(
      height: WsMetrics.rowMenu,
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          if (status case final status?)
            Icon(
              _stageIcon(status),
              size: WsMetrics.iconMd,
              color: _stageColor(ws, status),
            ),
          Expanded(
            child: Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: compactStyle(
                color ??
                    (status == null ? ws.textMuted : _stageColor(ws, status!)),
              ),
            ),
          ),
          if (trailing case final trailing?)
            Flexible(
              child: Text(
                trailing,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: muted,
              ),
            ),
          if (startedMs != null)
            Ticking(
              active: live && endedMs == null,
              builder: (_) => Text(_elapsed ?? '', style: muted),
            ),
        ],
      ),
    );
  }
}

class _Tail extends StatelessWidget {
  const _Tail({required this.lines, required this.failed});

  final List<String> lines;
  final bool failed;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      margin: const EdgeInsets.only(left: _indent, bottom: WsMetrics.space1),
      padding: const EdgeInsets.symmetric(
        horizontal: WsMetrics.space3,
        vertical: WsMetrics.space2,
      ),
      decoration: roundedBox(failed ? ws.dangerSubtle : ws.subtle),
      child: SelectionArea(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final line in lines.skip(
              math.max(0, lines.length - _tailLines),
            ))
              Text(
                line,
                maxLines: 1,
                softWrap: false,
                overflow: TextOverflow.ellipsis,
                style: monoStyle(
                  context,
                  color: failed ? ws.danger : ws.textMuted,
                ).copyWith(fontSize: WsMetrics.fsCaption),
              ),
          ],
        ),
      ),
    );
  }
}

class _Detail extends StatelessWidget {
  const _Detail(this.name, this.value);

  final String name;
  final String value;

  @override
  Widget build(BuildContext context) => Row(
    crossAxisAlignment: CrossAxisAlignment.baseline,
    textBaseline: TextBaseline.alphabetic,
    children: [
      SizedBox(
        width: WsMetrics.space7 * 2,
        child: Text(name, style: smallStyle(context.ws.text)),
      ),
      Expanded(
        child: Tooltip(
          message: value,
          child: Text(
            value,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: monoStyle(
              context,
              color: context.ws.textMuted,
            ).copyWith(fontSize: WsMetrics.fsSmall),
          ),
        ),
      ),
    ],
  );
}

class BackgroundSetupChip extends StatefulWidget {
  const BackgroundSetupChip({
    super.key,
    required this.setup,
    this.onOpenTerminal,
  });

  final BridgeWorktreeSetup setup;
  final ValueChanged<String>? onOpenTerminal;

  @override
  State<BackgroundSetupChip> createState() => _BackgroundSetupChipState();
}

class _BackgroundSetupChipState extends State<BackgroundSetupChip> {
  final _menu = OverlayPortalController();

  @override
  Widget build(BuildContext context) => AnchoredMenu(
    controller: _menu,
    end: true,
    onTapOutside: (_) => _menu.hide(),
    menu: (context) => FloatingPanel(
      width: _popoverWidth,
      padding: const EdgeInsets.all(WsMetrics.space3),
      child: WorktreeSetupCard(
        setup: widget.setup,
        onOpenTerminal: switch (widget.onOpenTerminal) {
          final open? => (terminal) {
            _menu.hide();
            open(terminal);
          },
          null => null,
        },
      ),
    ),
    child: Semantics(
      container: true,
      button: true,
      label:
          'Background setup is still running: '
          '${widget.setup.script?.name ?? 'Setup script'}. '
          'Show setup progress.',
      onTap: _menu.toggle,
      excludeSemantics: true,
      child: GhostButton(
        label: 'Background setup',
        icon: LucideIcons.loader,
        focusable: true,
        onPressed: _menu.toggle,
      ),
    ),
  );
}
