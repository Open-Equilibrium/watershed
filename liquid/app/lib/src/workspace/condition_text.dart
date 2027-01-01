import 'package:intl/intl.dart';

import '../rust/api/database.dart';
import 'cell_values.dart';
import 'table_cells.dart';

String saidText(List<BridgeSaid> said, NumberFormat numbers, String locale) => [
  for (final part in said)
    switch (part.kind) {
      .words || .name => part.text,
      .text => '“${part.text}”',
      .number => fieldNumberText(
        part.format,
        numbers,
        part.number,
        exact: true,
      ),
      .day => shownDay(part.text, locale),
    },
].join();
