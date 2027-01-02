const dayNames = {
  1: 'Mon',
  2: 'Tue',
  3: 'Wed',
  4: 'Thu',
  5: 'Fri',
  6: 'Sat',
  0: 'Sun',
};
const weekdays = {1, 2, 3, 4, 5};

Set<int> decodeDays(List<int> days) {
  if (days.isEmpty) return dayNames.keys.toSet();
  return days.every(dayNames.containsKey) ? days.toSet() : {};
}

List<int> encodeDays(Set<int> days) =>
    days.length == dayNames.length ? const [] : (days.toList()..sort());

String daysLabel(List<int> raw) {
  final days = decodeDays(raw);
  if (days.isEmpty) return 'Unknown days';
  if (days.length == dayNames.length) return 'Daily';
  if (days.length == weekdays.length && days.containsAll(weekdays)) {
    return 'Weekdays';
  }
  return days.map((day) => dayNames[day]).join(', ');
}
