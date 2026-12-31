part of 'automation_editor.dart';

extension _ValueEditing on _AutomationEditorState {
  TextEditingController _text(String key, String stored) {
    final text = _texts.putIfAbsent(key, () => own(TextEditingController()));
    if (!_focused.contains(key) && text.text != stored) {
      writeText(text, TextEditingValue(text: stored));
    }
    return text;
  }

  TokenField _typedValue(
    String key,
    String stored,
    String hint,
    ValueChanged<String> submit, {
    double width = 140,
  }) {
    final text = _text(key, stored);
    return TokenField(
      key: Key(key),
      controller: text,
      width: width,
      hint: hint,
      onFocus: (focused) {
        focused ? _focused.add(key) : _focused.remove(key);
        if (!focused) submit(text.text);
      },
      onSubmitted: submit,
    );
  }

  BridgeCell? _typed(BridgeField field, String typed) =>
      switch (field.kind.valueKind) {
        .number => switch (double.tryParse(typed.trim().replaceAll(',', '.'))) {
          final number? => numberValue(number),
          null => null,
        },
        .date => switch (DateTime.tryParse(typed.trim())) {
          final day? when storedDays.format(day) == typed.trim() => textValue(
            .date,
            storedDays.format(day),
          ),
          _ => null,
        },
        _ => textValue(.text, typed),
      };

  String _cellText(BridgeCell? cell) => switch (cell?.kind) {
    .number when cell!.number == cell.number.truncateToDouble() =>
      cell.number.isFinite
          ? BigInt.from(cell.number).toString()
          : cell.number.toString(),
    .number => cell!.number.toString(),
    .text || .date => cell!.text ?? '',
    _ => '',
  };

  Token _values(
    String key,
    BridgeField field,
    BridgeCell? value,
    String none,
    ValueChanged<BridgeCell> onSet,
  ) {
    final held = heldValues(value);
    final names = [
      for (final option in field.options)
        if (held.contains(option.id)) option.name,
    ];
    return Token(
      name: key,
      label: names.isEmpty ? none : names.join(', '),
      choices: [
        for (final option in field.options)
          (
            option.name,
            held.contains(option.id),
            () => onSet(toggledValue(field, value, option.id)),
          ),
      ],
    );
  }

  Widget _value(
    String key,
    BridgeField? field,
    BridgeCell? value,
    ValueChanged<BridgeCell> onSet, {
    bool clear = false,
  }) {
    if (field == null) return const SizedBox.shrink();
    switch (field.kind.valueKind) {
      case .select when _holdsSeveral(field):
        return _values(key, field, value, clear ? 'empty' : 'an option', onSet);
      case .select:
        return Token(
          name: key,
          label:
              field.options
                  .where((option) => option.id == value?.text)
                  .firstOrNull
                  ?.name ??
              (clear ? 'empty' : 'an option'),
          choices: [
            if (clear)
              ('empty', value?.kind == .empty, () => onSet(emptyValue)),
            for (final option in field.options)
              (
                option.name,
                option.id == value?.text,
                () => onSet(textValue(.select, option.id)),
              ),
          ],
        );
      case .checkbox:
        return Token(
          name: key,
          label: value?.checked ?? false ? 'checked' : 'not checked',
          choices: [
            (
              'checked',
              value?.checked ?? false,
              () => onSet(checkedValue(true)),
            ),
            (
              'not checked',
              !(value?.checked ?? false),
              () => onSet(checkedValue(false)),
            ),
          ],
        );
      default:
        return _typedValue(
          key,
          _cellText(value),
          switch (field.kind.valueKind) {
            .number => '0',
            .date => '2026-11-30',
            _ => clear ? 'empty' : 'text',
          },
          (typed) {
            if (typed == _cellText(value)) return;
            if (clear && typed.trim().isEmpty) return onSet(emptyValue);
            final cell = _typed(field, typed);
            if (cell != null) return onSet(cell);
            _state.report(
              field.kind.valueKind == .date
                  ? 'Type a date as 2026-11-30.'
                  : 'Type a number.',
            );
          },
        );
    }
  }
}
