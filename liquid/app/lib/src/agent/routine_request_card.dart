import 'package:flutter/material.dart';

import '../addressed_text.dart';
import '../format.dart';
import '../rust/api/routine_requests.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../confirm.dart';
import '../controls.dart';
import 'agent_ask.dart';
import 'agent_cards.dart';
import 'ask_text.dart';
import 'routine_requests.dart';

const _oneTime =
    'Liquid cannot tell which. T3 Code deletes a one-time Automation once it has '
    'run successfully.';

const _keepAsIs = 'Keep as is';

const _headingMost = 80;

class RoutineAsk(final AgentCards cards, final BridgeRoutineRequest request)
    extends StatelessWidget
    with AskCard, PlainAsk {
  this : super(key: ValueKey('routine ${request.id}'));

  @override
  AskHead get head => cards.headOf(
    'routine ${request.id}',
    LucideIcons.calendarClock,
    request.damaged
        ? _short && request.title.isNotEmpty
              ? 'Automation request “${request.title}” is damaged'
              : 'An Automation request is damaged'
        : _short
        ? 'Add Automation “${request.title}”?'
        : 'Add this Automation?',
    request.host,
    request.thread,
    request.askedMs.toInt(),
  );

  @override
  String get news => request.damaged
      ? 'has a damaged Automation request'
      : 'wants to add an Automation';

  @override
  Listenable? get changes =>
      request.schedule?.kind == .fixedTime ? cards.state.scheduledTasks : null;

  RoutineRequests get requests => cards.routines;

  bool get _short =>
      request.title.length <= _headingMost && !spellsHidden(request.title);

  String get _agent => head.asker;

  String get _host => requests.hostNameOf(request);

  String get _named => _short ? '“${request.title}”' : 'this Automation';

  List<Widget> get _name => [
    if (!_short) ...[
      const AskMuted('Name'),
      AskText(request.title, label: 'Name', height: 72),
    ],
  ];

  String? get _apart =>
      requests.connected(request) ? null : 'Liquid is not connected to $_host.';

  String get _checking => requests.connected(request)
      ? 'Liquid checks while it is open and connected to $_host.'
      : 'Liquid is not connected to $_host, so it is not checking now.';

  String? get _busy => switch (requests.stepOf(request)) {
    null => null,
    .adding => 'Adding to $_host…',
    _ when request.damaged => 'Dismissing…',
    _ => 'Waiting for $_host…',
  };

  bool _mayAsk(BridgeRoutineStanding? standing) =>
      standing != null && standing != .unresolved;

  @override
  AgentAsk ask(BuildContext context) {
    if (request.damaged) return _damaged();
    if (!request.unsettled) return _asking();
    return switch (requests.outcomeOf(request)) {
      .notThere when _mayAsk(requests.standingOf(request)) => _asking(),
      .changed => _told(
        'Changed',
        'The Automation exists on $_host, but has changed since this request. '
            'Liquid does not delete it.',
        'Keep as is closes this request and leaves the Automation as it is now. '
            'To remove it instead, delete $_named in T3 Code on $_host.',
        main: _keep(),
      ),
      .unproven => _told(
        'Origin uncertain',
        'An Automation with this ID exists on $_host and may run as scheduled. '
            'Liquid cannot confirm that this request created it or that it is '
            'unchanged.',
        'Keep as is closes this request. Neither choice deletes the Automation.',
        refusal: request.declined ? null : _decline(asks: true),
        main: _keep(),
      ),
      .moved => _told(
        'Moved',
        'The Automation moved to another host with the agent.',
        'Keep as is closes this request and leaves the Automation unchanged on '
            'the new host.',
        main: _keep(),
      ),
      .untraced => _gone(
        'Not found',
        '$_host did not confirm the Automation, and it is not there now.',
        request.once
            ? 'It may never have been created, may have run already or may '
                  'have been removed. $_oneTime'
            : 'It may never have been created or may have been removed. '
                  'Liquid cannot tell whether it ran.',
      ),
      .removed => _gone(
        'No longer there',
        '$_host confirmed the Automation, but it is no longer there.',
        request.once
            ? 'It may have run already or may have been removed. $_oneTime'
            : 'Liquid cannot tell whether it ran before it disappeared.',
      ),
      .stillThere => _told(
        'Declined, still there',
        'The Automation exists on $_host and may still run as scheduled. Liquid '
            'does not delete it.',
        'To remove it, delete $_named in T3 Code on $_host. This request '
            'stays open until Liquid can tell that the Automation is gone.',
      ),
      _ when request.declined => _told(
        'Declined, not confirmed',
        'Nothing was deleted. The Automation may exist on $_host and run at its '
            'times.',
        '$_checking This request stays open.',
      ),
      _ => _told(
        'Not confirmed',
        '$_host did not confirm the Automation. It may already exist and run as '
            'scheduled.',
        '$_checking Check again never creates the Automation a second time. '
            'Declining deletes nothing.',
        refusal: _decline(asks: true),
        main: _answer('Check again', requests.check, blocked: _apart),
      ),
    };
  }

  AgentAsk _card(
    String standing, {
    required List<Widget> box,
    required String then,
    (AskTone, String)? note,
    bool lasting = false,
    AskAnswer? refusal,
    AskAnswer? main,
  }) => AgentAsk(
    standing: standing,
    box: [..._name, ...box],
    then: then,
    lasting: lasting,
    note: note,
    sending: _busy,
    refusal: refusal,
    main: main,
  );

  AgentAsk _asking() {
    final standing = requests.standingOf(request);
    final connected = requests.connected(request);
    final blocked = switch (standing) {
      .accessEnded => 'This thread’s access to your Workspace has ended.',
      .timePassed => 'Its only time has passed, so it would never run.',
      _ when !request.readable =>
        'Liquid cannot read when this Automation would run.',
      _ when !connected =>
        'Liquid is not connected to $_host. Nothing was sent.',
      .otherHost =>
        'This request names ${requests.hostAskedFor(request)}, but $_agent '
            'runs on $_host.',
      .earlierThread =>
        'This request names an earlier thread. $_agent has continued in a new '
            'one.',
      .noAgent => 'This thread no longer belongs to an agent on $_host.',
      _
          when standing == .restricted ||
              (requests.agentOf(request)?.restricted ?? false) =>
        '$_agent does not have Full Access on $_host.',
      .ready || .restricted || .notConnected || .unresolved || null => null,
    };
    final forGood =
        connected ||
        standing == .accessEnded ||
        standing == .timePassed ||
        !request.readable;
    return _card(
      'asking',
      box: [
        AskMuted(promptSize(request.prompt)),
        AskText(request.prompt),
        _Facts({
          'Schedule': requests.timesOf(request),
          'Agent': _agent,
          'Agent host': connected && standing == .otherHost
              ? requests.hostAskedFor(request)
              : _host,
        }),
      ],
      then:
          blocked ??
          'Full access, unattended: each run can change files and run '
              'commands without asking you. Liquid cannot verify who sent the '
              'request.',
      lasting: blocked == null,
      note: blocked == null
          ? null
          : (.quiet, forGood ? 'Cannot be added' : 'Cannot be added now'),
      refusal: _decline(),
      main: _answer(
        'Add',
        requests.add,
        blocked:
            blocked ??
            (requests.mayAdd(request)
                ? null
                : 'Liquid is still checking this request.'),
      ),
    );
  }

  AgentAsk _damaged() {
    final known =
        request.host.isNotEmpty &&
        request.thread.isNotEmpty &&
        _agent != 'The agent';
    final why = request.prompt.isEmpty ? 'its prompt' : 'the full request';
    final who = known ? '' : 'which agent asked, or ';
    return _card(
      'damaged',
      box: [
        if (request.prompt.isNotEmpty) AskText(request.prompt),
        _Facts({
          if (request.schedule != null) 'Schedule': requests.timesOf(request),
          if (known) 'Agent': _agent,
          if (request.host.isNotEmpty) 'Agent host': _host,
          if (request.askedMs != 0)
            'Asked': dayAndClock(.fromMillisecondsSinceEpoch(request.askedMs)),
        }),
        Text(
          request.unsettled
              ? 'Liquid cannot tell ${who}whether the request was already '
                    'sent. If it was, the Automation may exist and run as '
                    'scheduled.'
              : 'Liquid cannot read $why, so it cannot add the Automation. '
                    'Nothing was sent.',
        ),
      ],
      then: request.unsettled
          ? 'Liquid sends nothing. To look for the Automation, open the '
                'scheduled tasks in T3 Code.'
          : 'If you still want it, ask ${known ? _agent : 'the agent'} to '
                'request it again.',
      note: (.quiet, 'Cannot be added'),
      main: _answer('Dismiss', requests.dismiss),
    );
  }

  AgentAsk _told(
    String status,
    String fact,
    String detail, {
    AskAnswer? refusal,
    AskAnswer? main,
  }) => _card(
    status,
    box: [Text(fact)],
    then: detail,
    note: (.warning, status),
    refusal: refusal,
    main: main,
  );

  AgentAsk _gone(String status, String fact, String causes) {
    final close = request.once ? 'Close request' : _keepAsIs;
    return _card(
      status,
      box: [AskMuted(requests.timesOf(request)), Text(fact), AskMuted(causes)],
      then:
          '$close only closes this request. Adding the Automation then takes a '
          'new request that you approve again. Decline also refuses this same '
          'request if it comes again in this thread.',
      note: (.warning, status),
      refusal: request.declined ? null : _decline(),
      main: _keep(close),
    );
  }

  AskAnswer _answer(
    String label,
    Future<String?> Function(BridgeRoutineRequest request) act, {
    String? blocked,
  }) => AskAnswer(
    label,
    (_) => act(request),
    spoken: '$label: ${request.title}',
    blocked: blocked,
  );

  AskAnswer _keep([String label = _keepAsIs]) => _answer(label, requests.keep);

  AskAnswer _decline({bool asks = false}) => AskAnswer(
    asks ? 'Decline…' : 'Decline',
    asks ? _askToDecline : (_) => requests.decline(request),
    spoken: 'Decline: ${request.title}',
  );

  Future<String?> _askToDecline(BuildContext context) async {
    final declines = await confirmAction(
      context,
      title: 'Decline $_named?',
      action: 'Decline',
      more: [
        ..._name,
        Text(
          'Liquid cannot delete the Automation safely, so it deletes nothing. If '
          'the Automation exists on $_host, it may keep running as scheduled '
          'until you delete it in T3 Code there. The request stays open until '
          'its outcome is clear.',
          style: DangerDialog.text(context),
        ),
      ],
    );
    return declines && context.mounted ? requests.decline(request) : null;
  }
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
