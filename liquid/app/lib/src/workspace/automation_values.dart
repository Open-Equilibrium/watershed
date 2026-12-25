part of 'automation_editor.dart';

extension _ValueEditing on _AutomationEditorState {
  TextEditingController _text(String key, String stored) {
    final text = _texts.putIfAbsent(key, TextEditingController.new);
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

  BridgeCell? _typed(BridgeField field, String typed) => switch (field.kind) {
    .number => switch (parseNumber(typed, numbersIn(context))) {
      final number? => numberValue(number),
      null => null,
    },
    .date => switch (parseDay(typed, daysIn(context))) {
      final day? => textValue(.date, storedDays.format(day)),
      null => null,
    },
    _ => textValue(.text, typed),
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
    switch (field.kind) {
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
        final held = value?.checked ?? false;
        return Token(
          name: key,
          label: tickedLabel(ticked: held),
          choices: [
            for (final ticked in const [true, false])
              (
                tickedLabel(ticked: ticked),
                ticked == held,
                () => onSet(checkedValue(ticked)),
              ),
          ],
        );
      default:
        final days = shownDays(daysIn(context));
        final shown = comparedText(field, value, numbersIn(context), days);
        final example = days.format(.utc(2026, 11, 30));
        return _typedValue(
          key,
          shown,
          switch (field.kind) {
            .number => '0',
            .date => example,
            _ => clear ? 'empty' : 'text',
          },
          (typed) {
            if (typed == shown) return;
            if (clear && typed.trim().isEmpty) return onSet(emptyValue);
            final cell = _typed(field, typed);
            if (cell != null) return onSet(cell);
            _state.report(
              field.kind == .date
                  ? 'Type a date as $example.'
                  : 'Type a number.',
            );
          },
        );
    }
  }
}
