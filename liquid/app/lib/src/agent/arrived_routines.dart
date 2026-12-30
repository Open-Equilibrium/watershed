import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../format.dart';
import '../hidden_characters.dart';
import '../owned_subtree.dart';
import '../rust/api/agents.dart';
import '../rust/api/handoff.dart';
import '../session/agents_state.dart';
import '../session/arrived_routines.dart';
import '../session/model_names.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'card_automations.dart';
import 'notice_box.dart';
import 'session_card_rows.dart';

const _rowsShown = 6;

class const PausedRoutines({
  super.key,
  required final SessionState state,
  required final HostAgent? hosted,
}) extends StatefulWidget {
  @override
  State<PausedRoutines> createState() => _PausedRoutinesState();
}

class _PausedRoutinesState() extends State<PausedRoutines> {
  ArrivedReview? _review;

  SessionState get _state => widget.state;

  Future<void> _start(
    HostAgent hosted,
    Iterable<BridgeArrivedRoutine> routines,
  ) async {
    _review?.dispose();
    final review = _review = ArrivedReview(_state, hosted);
    for (final routine in routines) {
      review.choose(routine, true);
    }
    review.addListener(() => setState(() {}));
    await review.start();
  }

  void _goOnWithout(HostAgent hosted, BridgeElsewhere elsewhere) => unawaited(
    showOwnedDialog<void>(
      context: context,
      builder: (_) =>
          _GoOnWithout(state: _state, hosted: hosted, elsewhere: elsewhere),
    ),
  );

  (String, String) _elsewhere(HostAgent hosted, BridgeElsewhere elsewhere) {
    final (agent, host) = (hosted.title, elsewhere.host);
    return switch (elsewhere.standing) {
      .silent => (
        'Did $agent arrive on $host?',
        '$host does not answer. The routines of $agent stay paused here, so '
            'that none runs twice.',
      ),
      .unlinked => (
        'Did $agent arrive on $host?',
        '$host is not linked here, so Liquid cannot ask it. The routines of '
            '$agent stay paused here, so that none runs twice.',
      ),
      .unclear => (
        'Did $agent arrive on $host?',
        '$host answers, but cannot say yet. The routines of $agent stay '
            'paused here, so that none runs twice. Wait a little. If this '
            'stays, update Meta-Harness on $host.',
      ),
      .forgotten => (
        'Did $agent arrive on $host?',
        '$host can no longer say. The routines of $agent stay paused here, so '
            'that none runs twice. Look on $host. If $agent is not there, '
            'unlink $host under Agent hosts in Settings.',
      ),
      .arrived => (
        '$agent arrived on $host',
        'The routines that moved are paused here, so that none runs twice. '
            'Start them on $host. They cannot start here any more, also if '
            '$agent was removed on $host.',
      ),
    };
  }

  @override
  void dispose() {
    _review?.dispose();
    super.dispose();
  }

  (String, String) _head(HostAgent hosted, List<BridgeArrivedRoutine> all) {
    final waiting = all.where((arrived) => arrived.waits).length;
    final came = all.every((arrived) => arrived.came);
    final off = all.where((arrived) => !arrived.routine.enabled).length;
    final passed = [
      for (final arrived in all)
        if (arrived.starts && arrived.timePassed) arrived.name,
    ];
    final agent = hosted.title;
    final (are, them) = all.length == 1
        ? ('It is', 'it')
        : ('They are', 'them');
    final title = came && _handoff == null || off == 0
        ? '${counted(all.length, 'routine')} came with the move'
        : '${counted(off, 'routine')} ${off == 1 ? 'is' : 'are'} paused';
    final until = switch (waiting) {
      _ when waiting == all.length => are,
      1 => '1 is',
      _ => '$waiting are',
    };
    return (
      title,
      switch (_handoff) {
        BridgeHandoff(state: .pending || .departing, :final label) =>
          '$agent is moving to $label. You start $them there.',
        BridgeHandoff(state: .departed, :final label) =>
          'The thread is on $label now, so ${all.length == 1 ? 'it' : 'they'} '
              'cannot run here. Try again in the chat brings $agent and its '
              'routines there.',
        _ when hosted.restricted && off > 0 =>
          '${off == all.length ? are : '$off of ${all.length} are'} paused. '
              'Liquid cannot start $them, because $agent does not '
              'have Full Access here. Turn $them on in T3 Code.',
        _ when waiting == 0 && passed.isNotEmpty =>
          'The time of ${joinedWithAnd(passed)} has passed, so nothing is '
              'left to start.',
        _ when waiting == 0 => 'Not managed by Liquid here.',
        _ when !came =>
          '$agent did not move. '
              '${all.length == 1 ? 'It stays' : 'They stay'} paused until you '
              'start $them here.',
        _ =>
          '$until paused until you start ${waiting == 1 ? 'it' : 'them'} here.',
      },
    );
  }

  BridgeHandoff? get _handoff => _state.thread.handoff.value;

  bool get _here => switch (_handoff?.state) {
    null || .failed => true,
    _ => false,
  };

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([_state.thread.handoff, _state.thread.arrived]),
    builder: (context, _) => _box(context),
  );

  Widget _box(BuildContext context) {
    final ws = context.ws;
    final hosted = widget.hosted;
    final all = _state.thread.arrived.value;
    final elsewhere = hosted != null && _here ? hosted.agent.elsewhere : null;
    if (all.isEmpty && elsewhere == null) return const SizedBox.shrink();
    final waiting = [
      for (final arrived in all)
        if (arrived.waits) arrived,
    ];
    final starting = _review?.starting ?? false;
    final failed = starting ? null : _review?.failure;
    final (title, text) = elsewhere != null
        ? _elsewhere(hosted!, elsewhere)
        : hosted == null
        ? (
            'Routines came with the move',
            '${_notConnected(_state, _state.thread.address)}.',
          )
        : failed ?? _head(hosted, all);
    final startable =
        hosted != null &&
        elsewhere == null &&
        _here &&
        !hosted.restricted &&
        !starting;
    return Container(
      margin: const .only(top: WsMetrics.space2),
      padding: const .symmetric(vertical: WsMetrics.space3),
      decoration: roundedBox(ws.subtle),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          Padding(
            padding: const .fromLTRB(10, 0, 10, WsMetrics.space1),
            child: Semantics(
              container: true,
              liveRegion: failed != null || elsewhere != null,
              child: Row(
                crossAxisAlignment: .start,
                spacing: 10,
                children: [
                  if (failed == null && elsewhere == null)
                    Icon(LucideIcons.circlePause, size: 16, color: ws.textFaint)
                  else
                    Icon(
                      LucideIcons.triangleAlert,
                      size: 16,
                      color: ws.warning,
                    ),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: .start,
                      children: [
                        Text(title, style: compactStyle(ws.text, .w600)),
                        Text(text, style: smallStyle(ws.textMuted)),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
          if (hosted != null)
            _Rows(
              routines: all,
              host: _state.hostNameOf(hosted.address),
              onStart: startable
                  ? (arrived) => unawaited(_start(hosted, [arrived]))
                  : null,
            ),
          if (hosted != null &&
              (elsewhere?.standing == .silent ||
                  elsewhere?.standing == .unlinked))
            Padding(
              padding: const .fromLTRB(10, WsMetrics.space2, 10, 0),
              child: Align(
                alignment: .centerLeft,
                child: SecondaryButton(
                  label: '${elsewhere!.host} is gone…',
                  onPressed: () => _goOnWithout(hosted, elsewhere),
                ),
              ),
            ),
          if (hosted != null && _here && elsewhere == null)
            Padding(
              padding: const .fromLTRB(10, WsMetrics.space2, 10, 0),
              child: Wrap(
                crossAxisAlignment: .center,
                spacing: WsMetrics.space3,
                children: [
                  if (waiting.isNotEmpty && !hosted.restricted)
                    PrimaryButton(
                      label: starting
                          ? 'Starting ${plural(waiting.length, 'routine')}…'
                          : 'Start ${plural(waiting.length, 'routine')} here',
                      onPressed: startable
                          ? () => unawaited(_start(hosted, waiting))
                          : null,
                      disabledReason:
                          'Waiting for ${_state.hostNameOf(hosted.address)}',
                    ),
                  Semantics(
                    container: true,
                    button: true,
                    child: InkWell(
                      onTap: () => unawaited(
                        showOwnedDialog<void>(
                          context: context,
                          builder: (_) => _ArrivedRoutinesDialog(
                            state: _state,
                            hosted: hosted,
                          ),
                        ),
                      ),
                      child: Text(
                        'Review…',
                        key: const Key('review-arrived'),
                        style: smallStyle(ws.accent),
                      ),
                    ),
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}

class const _GoOnWithout({
  required final SessionState state,
  required final HostAgent hosted,
  required final BridgeElsewhere elsewhere,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final BridgeElsewhere(:host, :job, :standing) = elsewhere;
    final linked = standing != .unlinked;
    final agent = hosted.title;
    final text = compactStyle(context.ws.text);
    return ActionDialog(
      title: 'Go on without $host?',
      actions: [
        DangerButton(
          label: '$host is gone',
          onPressed: () {
            Navigator.of(context).pop();
            unawaited(state.agents.goOnWithout(hosted, host, job));
          },
        ),
      ],
      children: [
        Text(
          'Confirm this only if $host no longer works'
          '${linked ? '' : ' or $agent is not there'}. Routines of $agent '
          'that are started here and on $host run twice.',
          style: text,
        ),
        Text(
          'If $host works again, look there at once and leave each routine on '
          'in only one place. ${linked ? 'Liquid notices $agent there, and '
                    'pauses these routines here again, only while the link to '
                    '$host is the same as during the move and $agent has not '
                    'moved on from here.' : 'Liquid does not notice $agent '
                    'there, also not after you link $host again.'}',
          style: text,
        ),
        Text(
          'This settles only this move of $agent. It starts nothing: you then '
          'start its routines here or move it again.',
          style: compactStyle(context.ws.textMuted),
        ),
      ],
    );
  }
}

class const _Rows({
  required final List<BridgeArrivedRoutine> routines,
  required final String host,
  required final ValueChanged<BridgeArrivedRoutine>? onStart,
}) extends StatefulWidget {
  @override
  State<_Rows> createState() => _RowsState();
}

class _RowsState() extends State<_Rows> {
  var _all = false;

  String _state(BridgeArrivedRoutine arrived) => switch (arrived) {
    _ when arrived.proposed => ' · not on ${widget.host} yet',
    _ when arrived.routine.enabled => ' · on',
    _ when arrived.timePassed => ' · time has passed',
    _ when !arrived.starts => ' · was paused',
    _ => '',
  };

  Widget _row(BuildContext context, BridgeArrivedRoutine arrived) {
    final ws = context.ws;
    final title = escapeHidden(arrived.routine.title);
    final start = widget.onStart;
    return CardRow(
      children: [
        Icon(LucideIcons.calendarClock, size: 16, color: ws.textFaint),
        Expanded(
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .start,
            children: [
              OneLine(title, const TextStyle(height: 1.2)),
              OneLine(
                '${scheduleLabel(arrived.routine.schedule)}${_state(arrived)}',
                TextStyle(
                  fontSize: WsMetrics.fsCaption,
                  fontWeight: WsMetrics.fwRegular,
                  height: 1.2,
                  color: ws.textMuted,
                ),
              ),
            ],
          ),
        ),
        if (start != null && arrived.canStart)
          SizedBox(
            width: 36,
            height: 24,
            child: FittedBox(
              child: Semantics(
                label: 'Start $title here',
                child: Switch(value: false, onChanged: (_) => start(arrived)),
              ),
            ),
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final count = widget.routines.length;
    final shown = _all || count <= _rowsShown ? count : _rowsShown;
    return Column(
      children: [
        for (final arrived in widget.routines.take(shown))
          KeyedSubtree(
            key: ValueKey(arrived.routine.identity),
            child: _row(context, arrived),
          ),
        if (shown < count)
          CardRow(
            onTap: () => setState(() => _all = true),
            children: [
              Text('Show all $count', style: smallStyle(context.ws.accent)),
            ],
          ),
      ],
    );
  }
}

Future<void> reviewOutsideTasks(
  BuildContext context,
  SessionState state,
  HostAgent hosted,
) async {
  final List<BridgeArrivedRoutine> found;
  try {
    found = await hosted.host.agentArrivedRoutines(
      hosted.agent.id,
      outside: true,
    );
  } on Object catch (error) {
    state.notify(.error, 'Could not read the scheduled tasks: $error');
    return;
  }
  if (!context.mounted) return;
  if (found.isEmpty) {
    state.notify(
      .info,
      'This thread has no scheduled task outside Liquid now.',
    );
    return;
  }
  await showOwnedDialog<void>(
    context: context,
    builder: (_) =>
        _ArrivedRoutinesDialog(state: state, hosted: hosted, outside: found),
  );
}

String _notConnected(SessionState state, String? address) =>
    'Liquid is not connected to ${state.hostNameOf(address)}';

class const _ArrivedRoutinesDialog({
  required final SessionState state,
  required final HostAgent hosted,
  final List<BridgeArrivedRoutine>? outside,
}) extends StatefulWidget {
  @override
  State<_ArrivedRoutinesDialog> createState() => _ArrivedRoutinesDialogState();
}

class _ArrivedRoutinesDialogState() extends State<_ArrivedRoutinesDialog> {
  late final _review = ArrivedReview(
    widget.state,
    widget.hosted,
    outside: widget.outside,
  );
  final _noticeKey = GlobalKey();
  ArrivedAnswer? _answered;

  @override
  void initState() {
    super.initState();
    _review.addListener(_updated);
  }

  @override
  void dispose() {
    _review.dispose();
    super.dispose();
  }

  void _updated() {
    if (_review.done) {
      Navigator.of(context).pop();
      return;
    }
    setState(() {});
    if (_review.answer == _answered) return;
    _answered = _review.answer;
    afterBuild(() {
      final notice = _noticeKey.currentContext;
      if (notice != null) unawaited(Scrollable.ensureVisible(notice));
    });
  }

  @override
  Widget build(BuildContext context) {
    final agent = _review.hosted.agent;
    final host = widget.state.hostNameOf(_review.hosted.address);
    final restricted = _review.hosted.restricted;
    final chosen = _review.chosen;
    final unread = _review.answer == .unread;
    final muted = compactStyle(context.ws.textMuted);
    final sendable = chosen > 0 && _review.choosable;
    final waits = _review.busy
        ? 'Waiting for $host'
        : unread
        ? 'The list has to be read again first'
        : 'Select a routine first';
    return ActionDialog(
      title: widget.outside == null
          ? 'Routines of “${agent.title}” on $host'
          : 'Manage scheduled tasks from outside Liquid?',
      width: 620,
      dismiss: unread || widget.outside == null ? 'Close' : null,
      actions: [
        if (widget.outside == null && _review.keepsPaused)
          SecondaryButton(
            label: chosen == 0 ? 'Keep paused' : 'Keep $chosen paused',
            onPressed: sendable ? () => unawaited(_review.manage()) : null,
            disabledReason: waits,
          )
        else
          PrimaryButton(
            label: chosen == 0
                ? 'Manage'
                : 'Manage ${plural(chosen, 'routine')}',
            onPressed: sendable ? () => unawaited(_review.manage()) : null,
            disabledReason: waits,
          ),
      ],
      children: [
        if (_review.answer case final answer?)
          Semantics(
            key: _noticeKey,
            container: true,
            liveRegion: true,
            child: NoticeBox(
              icon: LucideIcons.triangleAlert,
              iconColor: context.ws.warning,
              title: answer == .refused
                  ? 'Nothing was confirmed yet'
                  : unprovenArrival,
              description: switch (answer) {
                .unread =>
                  _review.connected
                      ? 'Liquid could not read the list again.'
                      : '${_notConnected(widget.state, _review.hosted.address)}.'
                            ' It reads the list again once connected.',
                _ when _review.differences.isEmpty =>
                  _review.error ??
                      'Your selection is unchanged. You can try again.',
                _ => _review.differences.join('\n'),
              },
            ),
          ),
        if (restricted)
          NoticeBox(
            icon: LucideIcons.lock,
            title: '${agent.title} does not have Full Access on $host',
            description:
                'You can still let Liquid manage these routines. Liquid can '
                'then show, pause and delete them. It cannot start, edit, turn '
                'on or apply them.',
          ),
        if (_review.routines.isNotEmpty)
          Text(
            widget.outside == null
                ? 'Nothing here starts by itself. Start routines on the card '
                      'behind this. Select the ones Liquid is to manage as '
                      'they are.'
                : 'These tasks run in this thread of ${agent.title} on $host. '
                      'Liquid has no record of creating them and does not '
                      'manage them. Select the ones to manage.',
            style: muted,
          ),
        for (final arrived in _review.routines)
          _ArrivedRoutine(
            key: ValueKey(arrived.routine.identity),
            arrived: arrived,
            host: host,
            model: switch (arrived.model) {
              final model? => modelNameOf(
                widget.state.thread.providers.value,
                model,
              ),
              null => 'Model unknown',
            },
            restricted: restricted,
            changed: _review.hasChanged(arrived),
            chosen: _review.isChosen(arrived),
            onChoose: _review.choosable
                ? (chosen) => _review.choose(arrived, chosen)
                : null,
          ),
        Text(
          widget.outside == null
              ? 'This starts nothing and pauses nothing. Routines you leave '
                    'out stay on the card. No permission changes.'
              : 'This starts nothing and changes no routine, permission or '
                    'access. Routines you leave out stay as they are.',
          style: muted,
        ),
      ],
    );
  }
}

class const _ArrivedRoutine({
  super.key,
  required final BridgeArrivedRoutine arrived,
  required final String host,
  required final String model,
  required final bool restricted,
  required final bool changed,
  required final bool chosen,
  required final ValueChanged<bool>? onChoose,
}) extends StatelessWidget {
  String get _when =>
      '${scheduleLabel(arrived.routine.schedule)} · '
      '${arrived.proposed
          ? 'not on $host yet'
          : arrived.routine.enabled
          ? 'on'
          : 'paused'}';

  String get _permission => switch (arrived.permissions) {
    final mode when restricted =>
      'Permission mode: ${permissionName(mode)}. Liquid cannot start it.',
    .fullAccess =>
      'Full Access, unattended. Each run can change files and run commands '
          'without asking you.',
    final mode =>
      '${permissionName(mode)}. Liquid can run only routines with Full Access.',
  };

  String get _run => switch (arrived.routine.delivery) {
    .queue => '$model · waits for the current turn',
    .steerOrStart => '$model · steers the current turn when it can',
    null => model,
  };

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final detail = smallStyle(ws.textMuted);
    final title = escapeHidden(arrived.routine.title);
    final onChoose = this.onChoose;
    return Row(
      crossAxisAlignment: .start,
      spacing: WsMetrics.space2,
      children: [
        Checkbox(
          key: Key('arrived-${arrived.routine.id}'),
          semanticLabel: title,
          value: chosen,
          onChanged: onChoose == null ? null : (next) => onChoose(next!),
        ),
        Expanded(
          child: Column(
            crossAxisAlignment: .stretch,
            spacing: WsMetrics.space1,
            children: [
              GestureDetector(
                onTap: onChoose == null ? null : () => onChoose(!chosen),
                child: ExcludeSemantics(
                  child: Text(title, style: compactStyle(ws.text, .w600)),
                ),
              ),
              Text(_when, style: smallStyle(ws.text)),
              if (changed)
                Text(
                  'Changed while this was open. Check it and select it again.',
                  style: smallStyle(ws.warning),
                ),
              if (arrived.proposed)
                Text(
                  'Its review is still open in the chat. '
                  '${restricted ? 'It cannot be applied without Full Access.' : 'Once '
                            'you keep it here, Apply creates it.'}',
                  style: detail,
                ),
              _Instructions(title: title, prompt: arrived.prompt),
              Text(_permission, style: detail),
              Text(_run, style: detail),
            ],
          ),
        ),
      ],
    );
  }
}

String _spelledOut(String prompt) => prompt
    .replaceAll('<U+', '<U+003C>U+')
    .split('\n')
    .map(escapeHidden)
    .join('\n');

class const _Instructions({
  required final String title,
  required final String prompt,
}) extends StatefulWidget {
  @override
  State<_Instructions> createState() => _InstructionsState();
}

class _InstructionsState() extends State<_Instructions> {
  final _scroll = ScrollController();
  var _focused = false;

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      container: true,
      label: 'Instructions of ${widget.title}',
      child: Container(
        constraints: const BoxConstraints(maxHeight: 120),
        decoration: roundedBox(ws.recess),
        foregroundDecoration: _focused
            ? roundedBox(null, border: ws.focus, width: WsMetrics.focusWidth)
            : null,
        child: Scrollbar(
          controller: _scroll,
          child: SingleChildScrollView(
            controller: _scroll,
            padding: const .all(WsMetrics.space3),
            child: Focus(
              onFocusChange: (focused) => setState(() => _focused = focused),
              child: Text(
                _spelledOut(widget.prompt),
                style: compactStyle(ws.text),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
