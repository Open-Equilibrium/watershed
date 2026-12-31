import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/same_content.dart';
import 'package:liquid/src/workspace/table_query.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';

void main() {
  setUpAll(() => initializeDateFormatting('de'));

  test('typed text becomes the value of its field, or none', () {
    final numbers = NumberFormat.decimalPattern('de');
    BridgeCell? typed(FieldKind kind, String text) =>
        typedValue(kind, text, numbers, 'de');
    for (final (kind, text, value) in <(FieldKind, String, BridgeCell?)>[
      (.text, ' a ', textValue(.text, ' a ')),
      (.text, ' ', emptyValue),
      (.number, ' 1.234,5 ', numberValue(1234.5)),
      (.number, '', emptyValue),
      (.number, 'many', null),
      (.number, numbers.symbols.INFINITY, null),
      (.date, '24.12.2026', textValue(.date, '2026-12-24')),
      (.date, '2026-12-24', textValue(.date, '2026-12-24')),
      (.date, '', emptyValue),
      (.date, 'soon', null),
    ]) {
      expect(
        sameContent(typed(kind, text), value),
        isTrue,
        reason: '${kind.name} “$text”',
      );
    }
    expect(misfit(.date, 'soon'), '“soon” is no date.');
    expect(misfit(.number, 'many'), '“many” is no number.');
  });

  test('a filter reads as a sentence, and one that asks nothing as none', () {
    const food = BridgeOption(id: 'food', name: 'Food', color: 0);
    BridgeField field(FieldKind kind, {bool several = false}) => BridgeField(
      id: 'it',
      name: 'It',
      kind: kind,
      options: const [food],
      formula: '',
      prefix: 'T',
      several: several,
    );
    final day = textValue(.date, '2026-12-24');
    for (final (field, match, value, label)
        in <(BridgeField, BridgeMatch, BridgeCell?, String?)>[
          (field(.text), .contains, textValue(.text, 'x'), 'contains x'),
          (field(.text), .empty, null, 'is empty'),
          (field(.number), .is_, numberValue(1234.5), 'is 1,234.5'),
          (field(.number), .above, numberValue(1), null),
          (field(.id), .is_, numberValue(7), 'is T-7'),
          (field(.checkbox), .is_, checkedValue(false), 'is not ticked'),
          (field(.select), .is_, textValue(.select, 'food'), 'is Food'),
          (
            field(.select),
            .isNot,
            textValue(.select, 'gone'),
            'is not a removed option',
          ),
          (
            field(.select, several: true),
            .is_,
            textValue(.select, 'food'),
            'contains any of Food',
          ),
          (field(.date), .below, day, 'is before Dec 24, 2026'),
          (field(.link), .thisRow, null, 'is this row'),
        ]) {
      expect(
        filterLabel(
          BridgeFilter(field: 'it', matches: match, value: value),
          [field],
          NumberFormat.decimalPattern('en_US'),
          shownDays('en_US'),
        ),
        label == null ? null : 'It $label',
      );
    }
    for (final (filter, label) in [
      (
        BridgeFilter(
          field: 'it',
          matches: .between,
          value: day,
          until: '2026-12-26',
        ),
        'It is between Dec 24, 2026 and Dec 26, 2026',
      ),
      (movingFilter('it', .thisWeek), 'It: this week'),
    ]) {
      expect(
        filterLabel(
          filter,
          [field(.date)],
          NumberFormat.decimalPattern('en_US'),
          shownDays('en_US'),
        ),
        label,
      );
    }
  });
}
