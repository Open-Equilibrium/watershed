import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/same_content.dart';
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
      (.number, '12,5%', numberValue(0.125)),
      (.number, '1 234', numberValue(1234)),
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
    expect(misfit(.date, 'soon'), '“soon” is not a date.');
    expect(misfit(.number, 'many'), '“many” is not a number.');
  });
}
