import 'package:intl/intl.dart';

import 'css_value.dart';

typedef MomentFormat = ({String days, bool whole});

final _days = RegExp(r'([yMd]+)([^yMd]+)([yMd]+)([^yMd]+)([yMd]+)');

List<Object?> localParts(List<Object?> children, MomentFormat format) {
  final [size, row as Json] = children;
  final parts = (row['children']! as List).cast<Json>().toList();
  Json props(Json node) => node['props']! as Json;
  Object? field(Json node) => props(node)['field'];
  if (field(parts.first) == 'month' && parts.length >= 5) {
    final order = _days.firstMatch(DateFormat.yMd(format.days).pattern!)!;
    final fields = {'M': parts[0], 'd': parts[2], 'y': parts[4]};
    parts.setRange(0, 5, [
      for (var i = 1; i <= 5; i++)
        i.isOdd
            ? fields[order[i]![0]]!
            : {
                ...parts[1],
                'children': [order[i]!.trim()],
              },
    ]);
  }
  if (format.whole && field(parts.last) == 'ampm') {
    final half = props(parts.removeLast())['value'];
    parts.removeLast();
    final index = parts.indexWhere((node) => field(node) == 'hour');
    final (hour, held) = (parts[index], props(parts[index]));
    final value = int.tryParse('${held['value']}');
    parts[index] = {
      ...hour,
      'props': {...held, 'half': half},
      if (value != null)
        'children': ['${value % 12 + (half == 'PM' ? 12 : 0)}'.padLeft(2, '0')],
    };
  }
  return [
    size,
    {...row, 'children': parts},
  ];
}
