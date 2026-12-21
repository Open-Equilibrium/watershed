import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../owned_subtree.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

enum _Mode { date, duration }

enum _Unit { minutes, hours, days }

Future<DateTime?> showCustomSnooze(BuildContext context, DateTime now) =>
    showOwnedDialog<DateTime>(
      context: context,
      builder: (context) => _CustomSnoozeDialog(now: now),
    );

class _CustomSnoozeDialog extends StatefulWidget {
  const _CustomSnoozeDialog({required this.now});

  final DateTime now;

  @override
  State<_CustomSnoozeDialog> createState() => _CustomSnoozeDialogState();
}

class _CustomSnoozeDialogState extends State<_CustomSnoozeDialog> {
  var _mode = _Mode.date;
  var _unit = _Unit.hours;
  late var _day = DateUtils.dateOnly(widget.now.add(const Duration(hours: 1)));
  late final _time = TextEditingController(
    text: _clock(widget.now.add(const Duration(hours: 1))),
  );
  final _amount = TextEditingController(text: '2');
  String? _error;

  static String _clock(DateTime at) =>
      '${at.hour.toString().padLeft(2, '0')}:'
      '${at.minute.toString().padLeft(2, '0')}';

  @override
  void dispose() {
    _time.dispose();
    _amount.dispose();
    super.dispose();
  }

  DateTime? _wake() {
    final now = DateTime.now();
    if (_mode == _Mode.duration) {
      final amount = int.tryParse(_amount.text.trim());
      if (amount == null || amount <= 0) return null;
      return now.add(switch (_unit) {
        _Unit.minutes => Duration(minutes: amount),
        _Unit.hours => Duration(hours: amount),
        _Unit.days => Duration(days: amount),
      });
    }
    final parts = _time.text.trim().split(':');
    final hour = parts.length == 2 ? int.tryParse(parts[0]) : null;
    final minute = parts.length == 2 ? int.tryParse(parts[1]) : null;
    if (hour == null || minute == null || hour > 23 || minute > 59) {
      return null;
    }
    final wake = DateTime(_day.year, _day.month, _day.day, hour, minute);
    return wake.isAfter(now) ? wake : null;
  }

  void _snooze() {
    final wake = _wake();
    if (wake == null) {
      setState(
        () => _error = _mode == _Mode.duration
            ? 'Enter a positive duration.'
            : 'Choose a valid date and time in the future.',
      );
      return;
    }
    Navigator.of(context).pop(wake);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = compactStyle(ws.textMuted);
    return ActionDialog(
      title: 'Custom snooze',
      actions: [PrimaryButton(label: 'Snooze', onPressed: _snooze)],
      children: [
        Text('Choose when snoozed threads return to your inbox.', style: muted),
        Segments<_Mode>(
          options: const [
            (_Mode.date, 'Date and time'),
            (_Mode.duration, 'Duration'),
          ],
          selected: _mode,
          onSelect: (mode) => setState(() {
            _mode = mode;
            _error = null;
          }),
        ),
        if (_mode == _Mode.date) ...[
          Text('Date', style: muted),
          Shortcuts(
            shortcuts: activateKeys,
            child: CalendarDatePicker(
              initialDate: _day,
              firstDate: DateUtils.dateOnly(widget.now),
              lastDate: widget.now.add(const Duration(days: 365 * 5)),
              onDateChanged: (day) => setState(() => _day = day),
            ),
          ),
          TextField(
            key: const Key('snooze time'),
            controller: _time,
            decoration: const InputDecoration(labelText: 'Time'),
            inputFormatters: [
              FilteringTextInputFormatter.allow(RegExp('[0-9:]')),
            ],
          ),
        ] else
          Row(
            spacing: WsMetrics.space3,
            children: [
              Expanded(
                child: TextField(
                  key: const Key('snooze amount'),
                  controller: _amount,
                  keyboardType: TextInputType.number,
                  inputFormatters: [
                    FilteringTextInputFormatter.digitsOnly,
                    LengthLimitingTextInputFormatter(6),
                  ],
                  decoration: const InputDecoration(labelText: 'Snooze for'),
                ),
              ),
              Segments<_Unit>(
                dense: true,
                options: const [
                  (_Unit.minutes, 'Minutes'),
                  (_Unit.hours, 'Hours'),
                  (_Unit.days, 'Days'),
                ],
                selected: _unit,
                onSelect: (unit) => setState(() => _unit = unit),
              ),
            ],
          ),
        if (_error case final error?)
          Text(error, style: TextStyle(color: ws.danger)),
      ],
    );
  }
}
