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

bool _runs(BridgeWorktreeSetup setup) => setup.phase == .running;

bool setupHoldsAgent(BridgeWorktreeSetup? setup) =>
    setup != null && _runs(setup) && !setup.handedOff;

String setupTitle(BridgeWorktreeSetup setup) => switch (setup.phase) {
  .running => 'Setting up worktree…',
  .done when setup.stages.any((stage) => stage.status == .failed) =>
    'Worktree ready, setup script failed',
  .done => 'Worktree ready',
  .failed => 'Worktree setup failed',
  .cancelled => 'Worktree setup cancelled',
};

String _stageName(BridgeSetupStageKind kind) => switch (kind) {
  .checkProject => 'Check project and base branch',
  .fetch => 'Fetch base branch',
  .checkout => 'Check out files',
  .submodules => 'Init submodules',
  .script => 'Run setup script',
  .agent => 'Start agent',
};

IconData _stageIcon(BridgeSetupStatus status) => switch (status) {
  .pending => LucideIcons.circle,
  .running => LucideIcons.loader,
  .done => LucideIcons.check,
  .skipped => LucideIcons.minus,
  .warning => LucideIcons.circleAlert,
  .failed => LucideIcons.x,
};

Color _stageColor(WsPalette ws, BridgeSetupStatus status) => switch (status) {
  .failed => ws.danger,
  .warning => ws.warning,
  .pending => ws.textDisabled,
  _ => ws.textMuted,
};

String? _trailing(BridgeSetupStage stage) => switch (stage.status) {
  .pending => null,
  .skipped => stage.detail ?? 'skipped',
  .running when stage.kind == .checkout && stage.percent != null =>
    '${stage.percent}%',
  _ => stage.detail,
};

class const WorktreeSetupCard({
  super.key,
  required final BridgeWorktreeSetup setup,
  final String? root,
  final VoidCallback? onCancel,
  final ValueChanged<String>? onOpenTerminal,
}) extends StatefulWidget {
  @override
  State<WorktreeSetupCard> createState() => _WorktreeSetupCardState();
}

class _WorktreeSetupCardState() extends State<WorktreeSetupCard> {
  var _details = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final setup = widget.setup;
    final running = _runs(setup);
    final checking = _stageOf(setup, .checkProject)?.status == .running;
    final script = _stageOf(setup, .script);
    final terminal = script == null || script.status == .pending
        ? null
        : setup.script?.terminal;
    final failed =
        setup.phase == .failed ||
        setup.phase == .cancelled ||
        script?.status == .failed;
    return Semantics(
      container: true,
      label: 'Worktree setup',
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          if (setup.handedOff && !running)
            _SetupRow(
              status: failed ? .failed : .done,
              label: setupTitle(setup),
              startedMs: setup.startedMs,
              endedMs: setup.endedMs,
              live: false,
            )
          else ...[
            if (!running && setup.phase != .done)
              _SetupRow(
                label: setupTitle(setup),
                color: setup.phase == .failed ? ws.danger : ws.textMuted,
                startedMs: setup.startedMs,
                endedMs: setup.endedMs,
                live: false,
              ),
            for (final stage in setup.stages) ...[
              _SetupRow(
                status: stage.status,
                label: stage.kind == .script
                    ? setup.script?.name ?? _stageName(stage.kind)
                    : _stageName(stage.kind),
                trailing: _trailing(stage),
                startedMs: stage.status == .skipped || stage.status == .pending
                    ? null
                    : stage.startedMs,
                endedMs: stage.endedMs ?? setup.endedMs,
                live: running,
              ),
              if (stage.kind == .script &&
                  (stage.status == .failed ||
                      stage.status == .running && stage.tail.isNotEmpty))
                _Tail(lines: stage.tail, failed: stage.status == .failed),
            ],
          ],
          if (setup.error case final error? when setup.phase == .failed)
            Padding(
              padding: const .only(left: _indent),
              child: SelectableText(error, style: smallStyle(ws.textMuted)),
            ),
          Padding(
            padding: const .only(left: _indent - buttonPadding),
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
              padding: const .only(left: _indent),
              child: Column(
                crossAxisAlignment: .stretch,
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

class const _SetupRow({
  required final String label,
  required final bool live,
  final BridgeSetupStatus? status,
  final Color? color,
  final String? trailing,
  final int? startedMs,
  final int? endedMs,
}) extends StatelessWidget {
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
        .copyWith(fontFeatures: const [.tabularFigures()]);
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
              overflow: .ellipsis,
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
                overflow: .ellipsis,
                style: muted,
              ),
            ),
          if (startedMs != null)
            Ticking(
              active: live && endedMs == null,
              since: startedMs,
              builder: (_) => Text(_elapsed ?? '', style: muted),
            ),
        ],
      ),
    );
  }
}

class const _Tail({
  required final List<String> lines,
  required final bool failed,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      margin: const .only(left: _indent, bottom: WsMetrics.space1),
      padding: const .symmetric(
        horizontal: WsMetrics.space3,
        vertical: WsMetrics.space2,
      ),
      decoration: roundedBox(failed ? ws.dangerSubtle : ws.subtle),
      child: SelectionArea(
        child: Column(
          crossAxisAlignment: .stretch,
          children: [
            for (final line in lines.skip(
              math.max(0, lines.length - _tailLines),
            ))
              Text(
                line,
                maxLines: 1,
                softWrap: false,
                overflow: .ellipsis,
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

class const _Detail(final String name, final String value)
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Row(
    crossAxisAlignment: .baseline,
    textBaseline: .alphabetic,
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
            overflow: .ellipsis,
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

class const BackgroundSetupChip({
  super.key,
  required final BridgeWorktreeSetup setup,
  final ValueChanged<String>? onOpenTerminal,
}) extends StatefulWidget {
  @override
  State<BackgroundSetupChip> createState() => _BackgroundSetupChipState();
}

class _BackgroundSetupChipState() extends State<BackgroundSetupChip> {
  final _menu = OverlayPortalController();

  @override
  Widget build(BuildContext context) => AnchoredMenu(
    controller: _menu,
    end: true,
    onTapOutside: (_) => _menu.hide(),
    menu: (context) => FloatingPanel(
      width: _popoverWidth,
      padding: const .all(WsMetrics.space3),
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
