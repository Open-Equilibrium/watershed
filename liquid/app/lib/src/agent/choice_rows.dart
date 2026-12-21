import '../menu.dart';

List<MenuRow> choiceRows<T>(
  Iterable<(T, String)> options,
  T held,
  void Function(T value) choose,
) => [
  for (final (value, label) in options)
    MenuRow(label: label, checked: value == held, onTap: () => choose(value)),
];
