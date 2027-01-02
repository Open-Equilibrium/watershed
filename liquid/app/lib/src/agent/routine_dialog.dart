import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../confirm.dart';
import '../controls.dart';
import '../owned_subtree.dart';
import '../owns.dart';
import '../pasted_keys/key_pastes.dart';
import '../random_hex.dart';
import '../rust/api/agents.dart';
import '../rust/api/database.dart' show deviceZone;
import '../rust/api/details.dart';
import '../rust/api/scheduled_tasks.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/agents_state.dart';
import '../session/session_state.dart';
import '../session/task_setup.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/cell_values.dart' show zonePlace;
import 'card_automations.dart';
import 'dialog_field.dart';
import 'task_setup_fields.dart';
import 'webhook_fields.dart';
import 'webhook_signature.dart';

enum Runs() {
  every,
  atTime,
  once,
  webhook,
}

const _days = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];

Future<void> showAddRoutine(
  BuildContext context,
  SessionState state,
  HostAgent hosted,
) => showOwnedDialog<void>(
  context: context,
  builder: (_) => RoutineDialog(
    title: 'Add Automation · ${hosted.name}',
    action: 'Add Automation',
    timeZone: state.scheduledTasks.hosts
        .where((on) => identical(on.host, hosted.host))
        .firstOrNull
        ?.timeZone,
    save: (id, routine) => state.agents.addRoutine(
      hosted,
      id,
      routine.title!,
      routine.prompt!,
      routine.schedule!,
      routine.delivery ?? .queue,
    ),
  ),
);

class const RoutineDialog({
  super.key,
  required final String title,
  required final String action,
  required final Future<BridgeAddedRoutine?> Function(
    String id,
    BridgeTaskEdit routine,
  )
  save,
  final String? timeZone,
  final BridgeScheduledTask? task,
  final TaskSetupDraft Function()? setup,
  final Widget? address,
  final Runs runs = .atTime,
}) extends StatefulWidget {
  @override
  State<RoutineDialog> createState() => _RoutineDialogState();
}

class _RoutineDialogState() extends State<RoutineDialog> with Owns {
  late final _id =
      widget.task?.automation.id ?? 'scheduled-task-${randomHex(12)}';
  late var _runs = widget.runs;
  late final _every = own(TextEditingController(text: '60'));
  late final _time = own(TextEditingController(text: '07:30'));
  late final _once = own(TextEditingController());
  late final _title = own(TextEditingController());
  late final _prompt = own(
    TextEditingController(
      text: widget.runs == .webhook ? defaultWebhookPrompt : '',
    ),
  );
  final _weekdays = <int>{1, 2, 3, 4, 5};
  String? _problem;
  final _problemKey = GlobalKey();
  String? _webhook;
  Delivery? _delivery = .queue;
  var _saving = false;
  String? _shown;
  late final _setup = widget.setup?.call();
  late final _filters = own(
    WebhookFilterDraft(widget.task?.webhook?.filters ?? const []),
  );

  late final _signature = own(
    WebhookSignatureDraft(widget.task?.webhook?.signature),
  );

  String? get _zone => widget.timeZone ?? _setup?.on.timeZone;

  String get _atLabel => switch (_zone) {
    final zone? when zone != deviceZone() => 'At · ${zonePlace(zone)}',
    _ => 'At',
  };

  bool get _wasWebhook => widget.task?.automation.schedule.kind == .webhook;

  bool get _filterable =>
      _runs == Runs.webhook &&
      switch (widget.task) {
        null => _setup != null,
        final task => !_wasWebhook || task.webhook != null,
      };

  Delivery? get _delivers => switch (_setup?.destination) {
    null => _delivery,
    .continue_ => _delivery ?? .queue,
    _ => null,
  };

  @override
  void initState() {
    super.initState();
    if (_setup case final setup?) listen(own(setup), () => setState(() {}));
    final task = widget.task;
    if (task == null) return;
    final schedule = task.automation.schedule;
    _title.text = task.automation.title;
    _prompt.text = task.prompt;
    _delivery = task.automation.delivery;
    switch (schedule.kind) {
      case .interval:
        _runs = Runs.every;
        _every.text = '${(schedule.everyMs ?? 0) ~/ 60000}';
      case .fixedTime:
        _runs = Runs.atTime;
        _time.text = schedule.timeOfDay ?? '';
        final days = [for (final day in schedule.weekdays) day.toInt()];
        _weekdays
          ..clear()
          ..addAll(days.isEmpty ? const [0, 1, 2, 3, 4, 5, 6] : days);
      case .once:
        _runs = Runs.once;
        if (_zone case final zone?) {
          _once.text =
              zonedTaskTime(
                zone: zone,
                value: schedule.runAt ?? '',
                toHost: true,
              ) ??
              '';
        }
      case .webhook:
        _runs = Runs.webhook;
    }
    _shown = _entered();
  }

  String _entered() => [
    _runs.name,
    _every.text,
    _time.text,
    _once.text,
    ..._weekdays.toList()..sort(),
  ].join(' ');

  BridgeSchedule? _schedule() {
    BridgeSchedule of(
      ScheduleKind kind, {
      int? everyMs,
      String? time,
      List<int> weekdays = const [],
      String? runAt,
    }) => BridgeSchedule(
      kind: kind,
      everyMs: everyMs,
      timeOfDay: time,
      weekdays: weekdays,
      runAt: runAt,
    );
    switch (_runs) {
      case Runs.every:
        final minutes = int.tryParse(_every.text.trim());
        if (minutes == null || minutes < 1) {
          _problem = 'Every is a number of minutes, at least 1.';
          return null;
        }
        return of(.interval, everyMs: minutes * 60000);
      case Runs.atTime:
        final time = _time.text.trim();
        if (!RegExp(r'^([01]\d|2[0-3]):[0-5]\d$').hasMatch(time)) {
          _problem = 'The time is HH:MM, such as 07:30.';
          return null;
        }
        return of(
          .fixedTime,
          time: time,
          weekdays: _weekdays.length == 7
              ? const []
              : (_weekdays.toList()..sort()),
        );
      case Runs.once:
        final zone = _zone;
        if (zone == null) {
          _problem = 'The host’s time zone is unavailable.';
          return null;
        }
        final at = zonedTaskTime(
          zone: zone,
          value: _once.text.trim(),
          toHost: false,
        );
        if (at == null) {
          _problem = 'Enter a date and time that occurs once, such as 2026-12-01 09:00.';
          return null;
        }
        return of(.once, runAt: at);
      case Runs.webhook:
        return of(.webhook);
    }
  }

  void _choose(Runs runs) => setState(() {
    _runs = runs;
    if (runs == .webhook && _prompt.text.trim().isEmpty) {
      _prompt.text = defaultWebhookPrompt;
    }
  });

  void _refuse(String problem) {
    setState(() => _problem = problem);
    afterBuild(() {
      final shown = _problemKey.currentContext;
      if (shown != null) unawaited(Scrollable.ensureVisible(shown));
    });
  }

  bool get _mayEndCheck => switch (widget.task?.webhook) {
    null => _wasWebhook && _runs != Runs.webhook,
    final webhook =>
      webhook.signature != null && (_runs != Runs.webhook || _signature.ends),
  };

  Future<bool> _confirmEnd() => widget.task?.webhook == null
      ? confirmDanger(
          context,
          title: 'This may end a signature check',
          action: 'Change schedule',
          text:
              'Liquid cannot read all settings of this webhook. If it checks a '
              'signature, T3 deletes the signing secret, and a later webhook '
              'needs it entered again.',
        )
      : confirmDanger(
          context,
          title: 'End the signature check?',
          action: 'End signature check',
          text: _runs == Runs.webhook
              ? 'Then anyone who has the URL can start this Automation. T3 deletes '
                    'the signing secret.'
              : 'T3 deletes the signing secret. A later webhook needs it '
                    'entered again.',
        );

  Future<void> _save() async {
    if (_saving) return;
    final prompt = _prompt.text.trim();
    setState(() => _problem = null);
    if (prompt.isEmpty) {
      _refuse('Enter a prompt.');
      return;
    }
    final task = widget.task;
    final rescheduled = _shown != _entered();
    final schedule = rescheduled ? _schedule() : null;
    if (rescheduled && schedule == null) {
      _refuse(_problem!);
      return;
    }
    final filters = _filterable && _filters.changed;
    final signature = _filterable && _signature.changed;
    final problem =
        _setup?.missing ??
        (filters ? _filters.problem : null) ??
        (signature ? _signature.problem : null);
    if (problem != null) {
      _refuse(problem);
      return;
    }
    if (_mayEndCheck && !await _confirmEnd() || !mounted) return;
    final setup = _setup?.changes;
    final title = _title.text.trim();
    setState(() => _saving = true);
    final added = await widget.save(
      _id,
      BridgeTaskEdit(
        title: _title.text == task?.automation.title
            ? null
            : title.isEmpty
            ? prompt.split('\n').first
            : title,
        prompt: _prompt.text == task?.prompt ? null : prompt,
        schedule: schedule,
        delivery: _delivers == task?.automation.delivery ? null : _delivers,
        filters: filters ? _filters.filters : null,
        signature: signature ? _signature.edit : null,
        project: setup?.project,
        destination: setup?.destination,
        workspace: setup?.workspace,
        model: setup?.model,
      ),
    );
    if (!mounted) return;
    setState(() => _saving = false);
    if (added == null) return;
    _signature.forget();
    if (added.webhook case final webhook?) {
      setState(() => _webhook = webhook);
    } else {
      Navigator.of(context).pop();
    }
  }

  Widget _webhookFields(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    spacing: WsMetrics.space4,
    children: [
      if (_wasWebhook) ?widget.address,
      if (_filterable) ...[
        WebhookFilterFields(_filters),
        WebhookSignatureFields(_signature),
      ],
      Text(
        'The prompt can use {{body.path}}, {{headers.name}}, {{query.name}}, '
        '{{body}} and {{request}}. Only what it names reaches the agent.',
        style: DangerDialog.text(context),
      ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final setup = _setup;
    if (_webhook case final webhook?) {
      return ActionDialog(
        title: widget.title,
        dismiss: 'Done',
        actions: const [],
        children: [WebhookAddress(webhook)],
      );
    }
    const wait = 'Wait until it is saved';
    return ActionDialog(
      title: widget.title,
      dismissible: !_saving,
      dismissReason: wait,
      actions: [
        PrimaryButton(
          key: const Key('routine-add'),
          label: widget.action,
          onPressed: _saving ? null : () => unawaited(_save()),
          disabledReason: wait,
        ),
      ],
      children: [
        if (setup != null) ...[
          TaskProjectFields(setup),
          TaskSetupFields(setup),
        ],
        DialogField(
          'Runs',
          child: Align(
            alignment: .centerLeft,
            child: Segments<Runs>(
              options: const [
                (.every, 'Every'),
                (.atTime, 'At a time'),
                (.once, 'Once'),
                (.webhook, 'Webhook'),
              ],
              selected: _runs,
              dense: true,
              onSelect: _choose,
            ),
          ),
        ),
        switch (_runs) {
          Runs.every => DialogField(
            'Minutes',
            child: TextField(
              controller: _every,
              decoration: const InputDecoration(isDense: true),
            ),
          ),
          Runs.atTime => DialogField(
            'Time',
            child: Column(
              crossAxisAlignment: .start,
              spacing: WsMetrics.space2,
              children: [
                SizedBox(
                  width: 96,
                  child: TextField(
                    controller: _time,
                    decoration: const InputDecoration(isDense: true),
                  ),
                ),
                Wrap(
                  spacing: WsMetrics.space1,
                  children: [
                    for (final (index, day) in _days.indexed)
                      FilterChip(
                        label: Text(day),
                        selected: _weekdays.contains((index + 1) % 7),
                        showCheckmark: false,
                        visualDensity: .compact,
                        onSelected: (on) => setState(() {
                          final weekday = (index + 1) % 7;
                          if (on) {
                            _weekdays.add(weekday);
                          } else if (_weekdays.length > 1) {
                            _weekdays.remove(weekday);
                          }
                        }),
                      ),
                  ],
                ),
              ],
            ),
          ),
          Runs.once => DialogField(
            _atLabel,
            child: TextField(
              controller: _once,
              decoration: const InputDecoration(
                isDense: true,
                hintText: '2026-12-01 09:00',
              ),
            ),
          ),
          Runs.webhook => _webhookFields(context),
        },
        DialogField(
          'Title',
          child: WithoutKeys(
            builder: (keys) => TextField(
              key: const Key('routine-title'),
              controller: _title,
              decoration: const InputDecoration(isDense: true),
              inputFormatters: [keys],
              contextMenuBuilder: keys.menu,
            ),
          ),
        ),
        DialogField(
          'Prompt',
          child: WithoutKeys(
            builder: (keys) => TextField(
              key: const Key('routine-prompt'),
              controller: _prompt,
              minLines: 3,
              maxLines: 6,
              decoration: const InputDecoration(isDense: true),
              inputFormatters: [keys],
              contextMenuBuilder: keys.menu,
            ),
          ),
        ),
        if (_delivers case final delivery?)
          DialogField(
            'Delivery',
            notes: [
              for (final (choice, _, meaning) in deliveryChoices)
                if (choice == delivery) meaning,
            ],
            child: Segments<Delivery>(
              options: [
                for (final (choice, name, _) in deliveryChoices) (choice, name),
              ],
              selected: delivery,
              dense: true,
              onSelect: (choice) => setState(() => _delivery = choice),
            ),
          ),
        if (_problem case final problem?)
          Text(
            problem,
            key: _problemKey,
            style: TextStyle(color: ws.danger),
          ),
      ],
    );
  }
}
