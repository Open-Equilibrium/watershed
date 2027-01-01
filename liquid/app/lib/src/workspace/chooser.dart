import 'package:flutter/material.dart';

import '../menu.dart';
import '../search_menu.dart';
import '../session/thread_search.dart' show holdsWords, searchWords;

typedef Choice<T> = ({T? item});

Future<Choice<T>?> chooseOne<T extends Object>(
  BuildContext context, {
  required Key dialogKey,
  required Key searchKey,
  required String search,
  required String none,
  required List<T> items,
  required String Function(T?) label,
  required Widget Function(T?) icon,
  required Key Function(T?) rowKey,
  String Function(T item)? detail,
  bool withNew = false,
  ValueChanged<String>? onNewName,
  String heading = 'Existing',
}) => searchDialog<Choice<T>>(context, (choose) {
  MenuRow row(T? item, [String typed = '']) => MenuRow(
    key: rowKey(item),
    leading: icon(item),
    label: label(item),
    detail: item == null ? null : detail?.call(item),
    onTap: () {
      if (item == null) onNewName?.call(typed);
      choose((item: item));
    },
  );
  final menu = SearchMenu(
    key: dialogKey,
    searchKey: searchKey,
    hint: search,
    empty: none,
    find: (typed) {
      final words = searchWords(typed);
      return Found(
        [
          for (final item in items)
            if (holdsWords(label(item), words)) row(item),
        ],
        heading: heading,
        first: [if (withNew) row(null, typed.trim())],
      );
    },
  );
  return onNewName != null ? SizedBox(height: 420, child: menu) : menu;
});
