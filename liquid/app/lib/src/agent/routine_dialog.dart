import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show Int64List;

import '../after_build.dart';
import '../controls.dart';
import '../owned_subtree.dart';
import '../random_hex.dart';
import '../rust/api/agents.dart';
import '../rust/api/details.dart';
import '../rust/api/scheduled_tasks.dart';
import '../session/agents_state.dart';
import '../session/task_setup.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/confirm_danger.dart';
import 'card_automations.dart';
import 'dialog_field.dart';
import 'task_setup_fields.dart';
import 'webhook_fields.dart';
import 'webhook_signature.dart';
import 'key_pastes.dart';

enum Runs { every, atTime, once, webhook }

const _days = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];

Future<void> showAddRoutine(
  BuildContext context,
  AgentsState agents,
  HostAgent hosted,
) => showOwnedDialog<void>(
  context: context,
  builder: (_) => RoutineDialog(
    title: 'Add routine · ${hosted.name}',
    action: 'Add routine',
    save: (id, routine) => agents.addRoutine(
      hosted,
      id,
      routine.title!,
      routine.prompt!,
      routine.schedule!,
      routine.delivery ?? BridgeDelivery.queue,
    ),
  ),
);

class RoutineDialog extends StatefulWidget {
  const RoutineDialog({
    super.key,
    required this.title,
    required this.action,
    required this.save,
    this.task,
    this.setup,
    this.address,
  });

  final String title;
  final String action;
  final Future<BridgeAddedRoutine?> Function(String id, BridgeTaskEdit routine)
  save;
  final BridgeScheduledTask? task;
  final TaskSetupDraft Function()? setup;
  final Widget? address;

  @override
  State<RoutineDialog> createState() => _RoutineDialogState();
}

class _RoutineDialogState extends State<RoutineDialog> {
  late final _id =
      widget.task?.automation.id ?? 'scheduled-task-${randomHex(12)}';
  var _runs = Runs.atTime;
  final _every = TextEditingController(text: '60');
  final _time = TextEditingController(text: '07:30');
  final _once = TextEditingController();
  final _title = TextEditingController();
  final _prompt = TextEditingController();
  final _weekdays = <int>{1, 2, 3, 4, 5};
  String? _problem;
  final _problemKey = GlobalKey();
  String? _webhook;
  BridgeDelivery? _delivery = BridgeDelivery.queue;
  var _saving = false;
  String? _shown;
  late final _setup = widget.setup?.call();
  late final _filters = WebhookFilterDraft(
    widget.task?.webhook?.filters ?? const [],
  );

  late final _signature = WebhookSignatureDraft(
    widget.task?.webhook?.signature,
  );

  bool get _wasWebhook =>
      widget.task?.automation.schedule.kind == BridgeScheduleKind.webhook;

  bool get _filterable =>
      _runs == Runs.webhook &&
      switch (widget.task) {
        null => _setup != null,
        final task => !_wasWebhook || task.webhook != null,
      };

  BridgeDelivery? get _delivers => switch (_setup?.destination) {
    null => _delivery,
    BridgeTaskDestination.continue_ => _delivery ?? BridgeDelivery.queue,
    _ => null,
  };

  @override
  void initState() {
    super.initState();
    _setup?.addListener(() => setState(() {}));
    final task = widget.task;
    if (task == null) return;
    final schedule = task.automation.schedule;
    _title.text = task.automation.title;
    _prompt.text = task.prompt;
    _delivery = task.automation.delivery;
    switch (schedule.kind) {
      case BridgeScheduleKind.interval:
        _runs = Runs.every;
        _every.text = '${(schedule.everyMs ?? 0) ~/ 60000}';
      case BridgeScheduleKind.fixedTime:
        _runs = Runs.atTime;
        _time.text = schedule.timeOfDay ?? '';
        final days = [for (final day in schedule.weekdays) day.toInt()];
        _weekdays
          ..clear()
          ..addAll(days.isEmpty ? const [0, 1, 2, 3, 4, 5, 6] : days);
      case BridgeScheduleKind.once:
        _runs = Runs.once;
        final at = DateTime.tryParse(schedule.runAt ?? '')?.toLocal();
        _once.text = at == null ? '' : '$at'.substring(0, 16);
      case BridgeScheduleKind.webhook:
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

  @override
  void dispose() {
    for (final field in [_every, _time, _once, _title, _prompt]) {
      field.dispose();
    }
    _setup?.dispose();
    _filters.dispose();
    _signature.dispose();
    super.dispose();
  }

  BridgeSchedule? _schedule() {
    BridgeSchedule of(
      BridgeScheduleKind kind, {
      int? everyMs,
      String? time,
      List<int> weekdays = const [],
      String? runAt,
    }) => BridgeSchedule(
      kind: kind,
      everyMs: everyMs,
      timeOfDay: time,
      weekdays: Int64List.fromList(weekdays),
      runAt: runAt,
    );
    switch (_runs) {
      case Runs.every:
        final minutes = int.tryParse(_every.text.trim());
        if (minutes == null || minutes < 1) {
          _problem = 'Every is a number of minutes, at least 1.';
          return null;
        }
        return of(BridgeScheduleKind.interval, everyMs: minutes * 60000);
      case Runs.atTime:
        final time = _time.text.trim();
        if (!RegExp(r'^([01]\d|2[0-3]):[0-5]\d$').hasMatch(time)) {
          _problem = 'The time is HH:MM, such as 07:30.';
          return null;
        }
        return of(
          BridgeScheduleKind.fixedTime,
          time: time,
          weekdays: _weekdays.length == 7
              ? const []
              : (_weekdays.toList()..sort()),
        );
      case Runs.once:
        final at = DateTime.tryParse(_once.text.trim());
        if (at == null) {
          _problem = 'The time is a date and time, such as 2026-12-01 09:00.';
          return null;
        }
        return of(BridgeScheduleKind.once, runAt: _iso(at));
      case Runs.webhook:
        return of(BridgeScheduleKind.webhook);
    }
  }

  void _choose(Runs runs) => setState(() {
    _runs = runs;
    if (runs == Runs.webhook && _prompt.text.trim().isEmpty) {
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
              ? 'Then anyone who has the URL can start this task. T3 deletes '
                    'the signing secret.'
              : 'T3 deletes the signing secret. A later webhook needs it '
                    'entered again.',
        );

  Future<void> _save() async {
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
        permissions: setup?.permissions,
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
    crossAxisAlignment: CrossAxisAlignment.stretch,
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
    return ActionDialog(
      title: widget.title,
      actions: [
        PrimaryButton(
          key: const Key('routine-add'),
          label: widget.action,
          onPressed: _saving ? null : () => unawaited(_save()),
          disabledReason: 'Wait until it is saved',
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
            alignment: Alignment.centerLeft,
            child: Segments<Runs>(
              options: const [
                (Runs.every, 'Every'),
                (Runs.atTime, 'At a time'),
                (Runs.once, 'Once'),
                (Runs.webhook, 'Webhook'),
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
              crossAxisAlignment: CrossAxisAlignment.start,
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
                        visualDensity: VisualDensity.compact,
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
            'At',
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
            child: Segments<BridgeDelivery>(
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

String _iso(DateTime local) {
  final offset = local.timeZoneOffset;
  final sign = offset.isNegative ? '-' : '+';
  final minutes = offset.inMinutes.abs();
  String two(int value) => value.toString().padLeft(2, '0');
  return '${local.year.toString().padLeft(4, '0')}-${two(local.month)}-'
      '${two(local.day)}T${two(local.hour)}:${two(local.minute)}:00'
      '$sign${two(minutes ~/ 60)}:${two(minutes % 60)}';
}
