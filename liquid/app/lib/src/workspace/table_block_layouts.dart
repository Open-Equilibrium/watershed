part of 'table_block.dart';

DateTime _thisMonth() => DateTime(DateTime.now().year, DateTime.now().month);

DateTime _today() => DateUtils.dateOnly(.now());

extension _TableBlockLayouts on _TableBlockState {
  void _shiftMonth(int by) => _update(
    () => _month = _tab.week
        ? DateTime(_month.year, _month.month, _month.day + 7 * by)
        : DateTime(_month.year, _month.month + by),
  );

  Future<void> _addDateField() async {
    try {
      final joined = _joinedNow;
      _setDate(
        joined == null
            ? (await _addFieldWrite('Date', .date)).field
            : await joined.addEverywhere('Date', .date),
      );
    } on Object {
      return;
    }
  }

  Widget _monthControls(String locale) {
    final ws = context.ws;
    final week = _tab.week;
    Widget arrow(Key key, IconData icon, String label, int by) => Semantics(
      button: true,
      label: label,
      child: GestureDetector(
        key: key,
        behavior: .opaque,
        onTap: () => _shiftMonth(by),
        child: Padding(
          padding: const .all(WsMetrics.space1),
          child: Icon(icon, size: 14, color: ws.textMuted),
        ),
      ),
    );
    return Row(
      mainAxisSize: .min,
      children: [
        Text(
          week
              ? weekLabel(_month, locale, _state.weekBegins)
              : DateFormat.yMMMM(locale).format(_month),
          style: compactStyle(ws.text),
        ),
        const SizedBox(width: WsMetrics.space2),
        arrow(
          const Key('previous month'),
          LucideIcons.chevronLeft,
          week ? 'Previous week' : 'Previous month',
          -1,
        ),
        GestureDetector(
          key: const Key('this month'),
          behavior: .opaque,
          onTap: () => _update(() => _month = week ? _today() : _thisMonth()),
          child: Padding(
            padding: const .symmetric(horizontal: WsMetrics.space1),
            child: Text('Today', style: compactStyle(ws.textMuted)),
          ),
        ),
        arrow(
          const Key('next month'),
          LucideIcons.chevronRight,
          week ? 'Next week' : 'Next month',
          1,
        ),
      ],
    );
  }

  Widget _spanControl() => GestureDetector(
    key: const Key('calendar span'),
    behavior: .opaque,
    onTap: () => _setWeek(!_tab.week),
    child: Text(
      _tab.week ? 'Month' : 'Week',
      style: compactStyle(context.ws.textMuted),
    ),
  );

  TableData _data(BridgeDatabase database, NumberFormat numbers, String days) =>
      _joined == null
      ? TableData(
          widget.views,
          _block,
          database: database,
          numbers: numbers,
          days: days,
        )
      : _joinedOf(_joined!, numbers, days);

  Future<void> _addGroupField() async {
    const values = ['Not started', 'In progress', 'Done'];
    try {
      if (_joinedNow case final joined?) {
        return _setGroup(await joined.addEverywhere('Status', .select, values));
      }
      final added = await _addFieldWrite('Status', .select);
      for (final (color, name) in values.indexed) {
        await _table.write(
          _table.change(
            .addOption,
            field: added.field,
            text: name,
            color: color,
          ),
        );
      }
      _setGroup(added.field);
    } on Object {
      return;
    }
  }

  BridgeField? _groupOf(BridgeDatabase database) {
    return database.fields
            .where(
              (field) =>
                  field.id == _tab.group && groupable.contains(field.kind),
            )
            .firstOrNull ??
        (_tab.layout == .board
            ? database.fields
                  .where(
                    (field) => field.kind == .select && field.id != tableColumn,
                  )
                  .firstOrNull
            : null);
  }

  BridgeField? _subGroupOf(BridgeDatabase database) {
    final group = _tab.layout == .calendar ? null : _groupOf(database);
    final sub = database.fields.byId(_tab.subGroup);
    return group == null ||
            sub == null ||
            sub.id == group.id ||
            !groupable.contains(sub.kind)
        ? null
        : sub;
  }

  BridgeField? _dateOf(BridgeDatabase database) {
    final dates = database.fields.where((field) => field.kind == .date);
    return dates.byId(_tab.date) ?? dates.firstOrNull;
  }
}
