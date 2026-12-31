import 'dart:async';

import 'package:flutter/material.dart';

import '../addressed_text.dart';
import '../controls.dart';
import '../format.dart';
import '../rust/api/routine_requests.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../confirm.dart';
import 'agent_card_frame.dart';
import 'routine_prompt.dart';
import 'routine_requests.dart';

const _oneTime =
    'Liquid cannot tell which. T3 Code deletes a one-time routine once it has '
    'run successfully.';

const _keepAsIs = 'Keep as is';

const _headingMost = 80;

class const RoutineRequestCard({
  super.key,
  required final RoutineRequests requests,
  required final BridgeRoutineRequest request,
  required final String agent,
}) extends StatelessWidget {
  String get _host => requests.hostNameOf(request);

  bool get _short =>
      request.title.length <= _headingMost && !spellsHidden(request.title);

  String get _named => _short ? '“${request.title}”' : 'this routine';

  String get _title => _short ? 'Add routine $_named?' : 'Add $_named?';

  List<Widget> get _name => [
    if (!_short) ...[
      const _Detail('Name'),
      RoutinePrompt(request.title, label: 'Name', height: 72),
    ],
  ];

  String? get _apart =>
      requests.connected(request) ? null : 'Liquid is not connected to $_host.';

  String get _checking =>
      'Liquid checks while it is open and connected to $_host.';

  String get _notChecking =>
      'Liquid is not connected to $_host, so it is not checking now.';

  String? get _busy => switch (requests.stepOf(request)) {
    null => null,
    .adding => 'Adding to $_host…',
    _ => 'Waiting for $_host…',
  };

  bool _mayAsk(BridgeRoutineStanding? standing) =>
      standing != null && standing != .unresolved;

  @override
  Widget build(BuildContext context) {
    if (request.damaged) return _damaged();
    if (requests.stepOf(request) == .adding) return _adding();
    if (!request.unsettled) return _asking();
    return switch (requests.outcomeOf(request)) {
      .notThere when _mayAsk(requests.standingOf(request)) => _asking(),
      .changed => _told(
        'Changed',
        'The routine exists on $_host, but has changed since this request. '
            'Liquid does not delete it.',
        'Keep as is closes this request and leaves the routine as it is now. '
            'To remove it instead, delete $_named in T3 Code on '
            '$_host.',
        [_keep()],
      ),
      .unproven => _told(
        'Origin uncertain',
        'A routine with this ID exists on $_host and may run as scheduled. '
            'Liquid cannot confirm that this request created it or that it is '
            'unchanged.',
        'Keep as is closes this request. Neither choice deletes the routine.',
        [if (!request.declined) _decline(asks: true), _keep()],
      ),
      .moved => _told(
        'Moved',
        'The routine moved to another host with the agent.',
        'Keep as is closes this request and leaves the routine unchanged on '
            'the new host.',
        [_keep()],
      ),
      .untraced => _gone(
        'Not found',
        '$_host did not confirm the routine, and it is not there now.',
        request.once
            ? 'It may never have been created, may have run already or may '
                  'have been removed. $_oneTime'
            : 'It may never have been created or may have been removed. '
                  'Liquid cannot tell whether it ran.',
      ),
      .removed => _gone(
        'No longer there',
        '$_host confirmed the routine, but it is no longer there.',
        request.once
            ? 'It may have run already or may have been removed. $_oneTime'
            : 'Liquid cannot tell whether it ran before it disappeared.',
      ),
      .stillThere => _told(
        'Declined, still there',
        'The routine exists on $_host and may still run as scheduled. Liquid '
            'does not delete it.',
        'To remove it, delete $_named in T3 Code on $_host. This '
            'request stays open until Liquid can tell that the routine is '
            'gone.',
      ),
      _ when request.declined => _told(
        'Declined, not confirmed',
        'Nothing was deleted. The routine may exist on $_host and run at its '
            'times.',
        requests.connected(request)
            ? 'Liquid checks while it is open and connected to $_host, and '
                  'says here when it finds the routine. This request stays '
                  'open.'
            : '$_notChecking This request stays open.',
      ),
      _ => _told(
        'Not confirmed',
        '$_host did not confirm the routine. It may already exist and run as '
            'scheduled.',
        '${requests.connected(request) ? _checking : _notChecking} Check again '
            'only checks the status. It never sends another request to create '
            'the routine. Declining deletes nothing.',
        [_decline(asks: true), _check()],
      ),
    };
  }

  Widget _damaged() {
    final known =
        request.host.isNotEmpty &&
        request.thread.isNotEmpty &&
        agent != 'The agent';
    final named = request.title.isNotEmpty;
    final why = request.prompt.isEmpty ? 'its prompt' : 'the full request';
    final who = known ? '' : 'which agent asked, or ';
    return AgentCardFrame(
      title: named && _short
          ? 'Routine request $_named is damaged'
          : 'A routine request is damaged',
      status: const _Status(
        'Cannot be added',
        icon: LucideIcons.ban,
        muted: true,
      ),
      actions: [
        SecondaryButton(
          label: 'Dismiss',
          onPressed: _busy == null
              ? () => unawaited(requests.dismiss(request))
              : null,
        ),
      ],
      children: [
        ..._name,
        if (request.prompt.isNotEmpty) RoutinePrompt(request.prompt),
        _Facts({
          if (request.schedule != null) 'Schedule': request.times,
          if (known) 'Agent': agent,
          if (request.host.isNotEmpty) 'Agent host': _host,
          if (request.askedMs != 0)
            'Asked': dayAndClock(.fromMillisecondsSinceEpoch(request.askedMs)),
        }),
        if (request.unsettled) ...[
          _Fact(
            'Liquid cannot tell ${who}whether the request was already sent. If it was, the routine may exist and run as scheduled.',
          ),
          const _Detail(
            'Liquid sends nothing. To look for the routine, open the scheduled tasks in T3 Code.',
          ),
        ] else ...[
          _Fact(
            'Liquid cannot read $why, so it cannot add the routine. Nothing was sent.',
          ),
          _Detail(
            'If you still want it, ask ${known ? agent : 'the agent'} to request it again.',
          ),
        ],
      ],
    );
  }

  Widget _adding() => AgentCardFrame(
    key: const ValueKey('adding'),
    title: _title,
    status: _Status(_busy!, icon: LucideIcons.calendarClock, muted: true),
    actions: [_decline(), _add()],
    children: _name,
  );

  Widget _asking() {
    final standing = requests.standingOf(request);
    final connected = requests.connected(request);
    final blocked = switch (standing) {
      .accessEnded => 'This thread’s access to your Workspace has ended.',
      .timePassed => 'Its only time has passed, so it would never run.',
      _ when !request.readable =>
        'Liquid cannot read when this routine would run.',
      _ when !connected =>
        'Liquid is not connected to $_host. Nothing was sent.',
      .otherHost =>
        'This request names ${requests.hostAskedFor(request)}, but $agent '
            'runs on $_host.',
      .earlierThread =>
        'This request names an earlier thread. $agent has continued in a new '
            'one.',
      .noAgent => 'This thread no longer belongs to an agent on $_host.',
      _
          when standing == .restricted ||
              (requests.agentOf(request)?.restricted ?? false) =>
        '$agent does not have Full Access on $_host.',
      .ready || .restricted || .notConnected || .unresolved || null => null,
    };
    if (blocked != null) {
      final asked = connected && standing == .otherHost
          ? requests.hostAskedFor(request)
          : _host;
      return AgentCardFrame(
        key: const ValueKey('asking'),
        title: _title,
        status: _Status(
          connected ||
                  standing == .accessEnded ||
                  standing == .timePassed ||
                  !request.readable
              ? 'Cannot be added'
              : 'Cannot be added now',
          icon: LucideIcons.ban,
          muted: true,
        ),
        actions: [
          _decline(),
          _add(blocked: blocked),
        ],
        children: [
          ..._details(asked, earlier: standing == .earlierThread),
          _Fact(blocked),
        ],
      );
    }
    return AgentCardFrame(
      key: const ValueKey('asking'),
      title: _title,
      status: const _Status('Waiting for you', icon: LucideIcons.shield),
      actions: [
        _decline(),
        _add(
          blocked: requests.mayAdd(request)
              ? null
              : 'Liquid is still checking this request.',
        ),
      ],
      children: _details(_host),
    );
  }

  List<Widget> _details(String host, {bool earlier = false}) => [
    ..._name,
    _Detail(promptSize(request.prompt)),
    RoutinePrompt(request.prompt),
    _Facts({
      'Schedule': request.times,
      'Agent': agent,
      'Agent host': host,
      'Permissions':
          'Full access, unattended. Each run can change files and run '
          'commands without asking you.',
    }),
    _Detail(
      'Requested for ${earlier ? 'an earlier' : 'this'} thread. Liquid cannot '
      'verify who sent the request.',
    ),
  ];

  Widget _told(
    String status,
    String fact,
    String detail, [
    List<Widget> actions = const [],
  ]) => AgentCardFrame(
    key: ValueKey(status),
    title: _title,
    status: _Status(status),
    actions: actions,
    children: [..._name, _Fact(fact), _Detail(detail)],
  );

  Widget _gone(String status, String fact, String causes) {
    final close = request.once ? 'Close request' : _keepAsIs;
    return AgentCardFrame(
      key: ValueKey(status),
      title: _title,
      status: _Status(status),
      actions: [if (!request.declined) _decline(), _keep(close)],
      children: [
        ..._name,
        _Detail(request.times),
        _Fact(fact),
        _Detail(causes),
        _Detail(
          '$close only closes this request. Adding the routine then takes a '
          'new request that you approve again. Decline also refuses this same '
          'request if it comes again in this thread.',
        ),
      ],
    );
  }

  String _spoken(String label) => '$label: ${request.title}';

  Widget _add({String? blocked}) =>
      _primary('Add', _busy ?? blocked, requests.add);

  Widget _check() => _primary('Check again', _busy ?? _apart, requests.check);

  Widget _keep([String label = _keepAsIs]) =>
      _primary(label, _busy, requests.keep);

  Widget _primary(
    String label,
    String? reason,
    Future<void> Function(BridgeRoutineRequest request) act,
  ) => PrimaryButton(
    label: label,
    semanticsLabel: _spoken(label),
    disabledReason: reason,
    onPressed: reason == null ? () => unawaited(act(request)) : null,
  );

  Widget _decline({bool asks = false}) {
    final reason = _busy;
    return Builder(
      builder: (context) => SecondaryButton(
        label: asks ? 'Decline…' : 'Decline',
        semanticsLabel: _spoken('Decline'),
        disabledReason: reason,
        onPressed: reason != null
            ? null
            : () => unawaited(
                asks ? _askToDecline(context) : requests.decline(request),
              ),
      ),
    );
  }

  Future<void> _askToDecline(BuildContext context) async {
    final declines = await confirmAction(
      context,
      title: 'Decline $_named?',
      action: 'Decline',
      more: [
        ..._name,
        Text(
          'Liquid cannot delete the routine safely, so it deletes nothing. If '
          'the routine exists on $_host, it may keep running as scheduled '
          'until you delete it in T3 Code there. The request stays open until '
          'its outcome is clear.',
          style: DangerDialog.text(context),
        ),
      ],
    );
    if (declines && context.mounted) await requests.decline(request);
  }
}

class const SettledRoutineLine(final SettledRoutine routine, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    liveRegion: true,
    child: routine.added ? TaskLine(routine.text) : CardLine(routine.text),
  );
}

class const _Status(
  final String text, {
  final IconData icon = LucideIcons.triangleAlert,
  final bool muted = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final color = muted ? ws.textMuted : ws.warning;
    return Semantics(
      liveRegion: true,
      child: Row(
        mainAxisSize: .min,
        spacing: WsMetrics.space2,
        children: [
          SmallIcon(icon, color),
          Flexible(child: AddressedText(text, style: compactStyle(color))),
        ],
      ),
    );
  }
}

class const _Fact(final String text) extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      AddressedText(text, style: uiStyle(context.ws.text));
}

class const _Detail(final String text) extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      AddressedText(text, style: compactStyle(context.ws.textMuted));
}

class const _Facts(final Map<String, String> facts) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Table(
      columnWidths: const {0: IntrinsicColumnWidth()},
      children: [
        for (final MapEntry(:key, :value) in facts.entries)
          TableRow(
            children: [
              Padding(
                padding: const .only(right: WsMetrics.space5, bottom: 2),
                child: Text(key, style: compactStyle(ws.textMuted)),
              ),
              AddressedText(value, style: compactStyle(ws.text)),
            ],
          ),
      ],
    );
  }
}
