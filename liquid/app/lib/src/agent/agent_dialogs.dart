import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show Int64List;

import '../controls.dart';
import '../owned_subtree.dart';
import '../workspace/page_icon.dart';
import '../rust/api/agents.dart';
import '../rust/api/details.dart';
import '../rust/api/scheduled_tasks.dart';
import '../session/agents_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'card_automations.dart';

Future<void> showRenameAgent(
  BuildContext context,
  AgentsState agents,
  HostAgent hosted,
) async {
  final name = hosted.agent.title;
  final typed = await showOwnedDialog<String>(
    context: context,
    builder: (_) => _TextDialog(
      title: 'Rename agent',
      action: 'Rename',
      initial: name,
      hint: 'Up to 40 characters.',
    ),
  );
  final chosen = typed?.trim();
  if (chosen != null && chosen.isNotEmpty && chosen != name) {
    await agents.update(hosted, 'rename the agent', rename: chosen);
  }
}

Future<void> showAgentIcon(
  BuildContext context,
  AgentsState agents,
  HostAgent hosted,
) async {
  final icon = await showOwnedDialog<String>(
    context: context,
    builder: (dialog) => Dialog(
      child: SizedBox(
        width: 340,
        height: 420,
        child: IconPicker(
          icon: hosted.agent.icon,
          onIcon: (icon) => Navigator.of(dialog).pop(icon),
        ),
      ),
    ),
  );
  if (icon != null && icon != hosted.agent.icon) {
    await agents.update(hosted, 'change the icon', icon: icon);
  }
}

void showEditInstructions(
  BuildContext context,
  AgentsState agents,
  HostAgent hosted,
) => unawaited(
  showOwnedDialog<void>(
    context: context,
    builder: (_) => _InstructionsDialog(agents: agents, hosted: hosted),
  ),
);

class _InstructionsDialog extends StatefulWidget {
  const _InstructionsDialog({required this.agents, required this.hosted});

  final AgentsState agents;
  final HostAgent hosted;

  @override
  State<_InstructionsDialog> createState() => _InstructionsDialogState();
}

class _InstructionsDialogState extends State<_InstructionsDialog> {
  late final _read = widget.agents.instructions(widget.hosted);

  @override
  Widget build(BuildContext context) => LoadedDialog(
    title: 'Instructions · ${widget.hosted.name}',
    load: _read,
    builder: (_, text) => switch (text) {
      final text? => _TextDialog(
        title: 'Instructions · ${widget.hosted.name}',
        action: 'Save',
        initial: text,
        hint: 'The first line, # name, is the agent’s name.',
        lines: 12,
        onSave: (saved) {
          if (saved != text) {
            unawaited(widget.agents.setInstructions(widget.hosted, saved));
          }
        },
      ),
      null => ActionDialog(
        title: 'Instructions · ${widget.hosted.name}',
        actions: const [],
        dismiss: 'Cancel',
        children: const [],
      ),
    },
  );
}

class _TextDialog extends StatefulWidget {
  const _TextDialog({
    required this.title,
    required this.action,
    required this.initial,
    required this.hint,
    this.lines = 1,
    this.onSave,
  });

  final String title;
  final String action;
  final String initial;
  final String hint;
  final int lines;
  final void Function(String text)? onSave;

  @override
  State<_TextDialog> createState() => _TextDialogState();
}

class _TextDialogState extends State<_TextDialog> {
  late final _text = TextEditingController(text: widget.initial);

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  void _save() {
    widget.onSave?.call(_text.text);
    Navigator.of(context).pop(_text.text);
  }

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: widget.title,
    actions: [PrimaryButton(label: widget.action, onPressed: _save)],
    children: [
      TextField(
        key: const Key('agent-text'),
        controller: _text,
        autofocus: true,
        minLines: widget.lines,
        maxLines: widget.lines,
        decoration: const InputDecoration(isDense: true),
      ),
      Text(widget.hint, style: DangerDialog.text(context)),
    ],
  );
}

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
    save: (routine) => agents.addRoutine(
      hosted,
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
  });

  final String title;
  final String action;
  final Future<BridgeAddedRoutine?> Function(BridgeTaskEdit routine) save;
  final BridgeScheduledTask? task;

  @override
  State<RoutineDialog> createState() => _RoutineDialogState();
}

class _RoutineDialogState extends State<RoutineDialog> {
  var _runs = Runs.atTime;
  final _every = TextEditingController(text: '60');
  final _time = TextEditingController(text: '07:30');
  final _once = TextEditingController();
  final _title = TextEditingController();
  final _prompt = TextEditingController();
  final _weekdays = <int>{1, 2, 3, 4, 5};
  String? _problem;
  String? _webhook;
  BridgeDelivery? _delivery = BridgeDelivery.queue;
  var _saving = false;
  String? _shown;

  @override
  void initState() {
    super.initState();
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

  Future<void> _save() async {
    final prompt = _prompt.text.trim();
    setState(() => _problem = null);
    if (prompt.isEmpty) {
      setState(() => _problem = 'A routine needs a prompt.');
      return;
    }
    final task = widget.task;
    final rescheduled = _shown != _entered();
    final schedule = rescheduled ? _schedule() : null;
    if (rescheduled && schedule == null) {
      setState(() {});
      return;
    }
    final title = _title.text.trim();
    setState(() => _saving = true);
    final added = await widget.save(
      BridgeTaskEdit(
        title: _title.text == task?.automation.title
            ? null
            : title.isEmpty
            ? prompt.split('\n').first
            : title,
        prompt: _prompt.text == task?.prompt ? null : prompt,
        schedule: schedule,
        delivery: _delivery == task?.automation.delivery ? null : _delivery,
      ),
    );
    if (!mounted) return;
    setState(() => _saving = false);
    if (added == null) return;
    if (added.webhook case final webhook?) {
      setState(() => _webhook = webhook);
    } else {
      Navigator.of(context).pop();
    }
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final label = compactStyle(ws.textMuted);
    Widget field(String text, Widget child) => Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(
          width: 72,
          child: Padding(
            padding: const EdgeInsets.only(top: WsMetrics.space2),
            child: Text(text, style: label),
          ),
        ),
        Expanded(child: child),
      ],
    );
    if (_webhook case final webhook?) {
      return ActionDialog(
        title: widget.title,
        dismiss: 'Done',
        actions: const [],
        children: [
          field(
            'URL',
            Row(
              children: [
                Expanded(
                  child: SelectableText(
                    webhook,
                    key: const Key('routine-webhook'),
                    style: monoStyle(context),
                  ),
                ),
                GhostButton(
                  label: 'Copy',
                  onPressed: () => unawaited(
                    Clipboard.setData(ClipboardData(text: webhook)),
                  ),
                ),
              ],
            ),
          ),
          Text(
            'It reaches only this agent host.',
            style: DangerDialog.text(context),
          ),
        ],
      );
    }
    return ActionDialog(
      title: widget.title,
      actions: [
        PrimaryButton(
          key: const Key('routine-add'),
          label: widget.action,
          onPressed: _saving ? null : () => unawaited(_save()),
          disabledReason: 'Wait until the routine is saved',
        ),
      ],
      children: [
        field(
          'Runs',
          Align(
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
              onSelect: (runs) => setState(() => _runs = runs),
            ),
          ),
        ),
        switch (_runs) {
          Runs.every => field(
            'Minutes',
            TextField(
              controller: _every,
              decoration: const InputDecoration(isDense: true),
            ),
          ),
          Runs.atTime => field(
            'Time',
            Column(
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
          Runs.once => field(
            'At',
            TextField(
              controller: _once,
              decoration: const InputDecoration(
                isDense: true,
                hintText: '2026-12-01 09:00',
              ),
            ),
          ),
          Runs.webhook => Text(
            'The prompt can use {{body.path}}, {{headers.name}}, '
            '{{query.name}} and {{body}}.',
            style: DangerDialog.text(context),
          ),
        },
        field(
          'Title',
          TextField(
            controller: _title,
            decoration: const InputDecoration(isDense: true),
          ),
        ),
        field(
          'Prompt',
          TextField(
            key: const Key('routine-prompt'),
            controller: _prompt,
            minLines: 3,
            maxLines: 6,
            decoration: const InputDecoration(isDense: true),
          ),
        ),
        if (_delivery case final delivery?)
          field(
            'Delivery',
            Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: WsMetrics.space2,
              children: [
                Segments<BridgeDelivery>(
                  options: [
                    for (final (choice, name, _) in deliveryChoices)
                      (choice, name),
                  ],
                  selected: delivery,
                  dense: true,
                  onSelect: (choice) => setState(() => _delivery = choice),
                ),
                for (final (choice, _, meaning) in deliveryChoices)
                  if (choice == delivery) Text(meaning, style: label),
              ],
            ),
          ),
        if (_problem case final problem?)
          Text(problem, style: TextStyle(color: ws.danger)),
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
