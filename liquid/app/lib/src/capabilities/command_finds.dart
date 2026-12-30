import '../workspace/command_center.dart' show CommandItem;
import '../theme/icons.dart';
import 'area_state.dart';

final _word = RegExp(r'^(prompt|command)s?$', caseSensitive: false);

List<CommandItem> skillFinds(
  CapabilitiesState caps,
  String typed, {
  required void Function(String id) open,
  required void Function() newSkill,
}) {
  final tree = caps.tree.value;
  if (tree == null || !_word.hasMatch(typed.trim())) return const [];
  final own = [
    for (final called in [true, false])
      for (final skill in tree.skills)
        if (skill.byName == called) skill,
  ];
  CommandItem find(String id, String label, String? detail) => CommandItem(
    group: 'Skills',
    icon: LucideIcons.bookText,
    label: label,
    detail: detail,
    run: () async => open(id),
  );
  return [
    for (final skill in own) find(skill.id, skill.shown, skill.description),
    for (final skill in tree.liquidSkills)
      find(liquidId(skill.name), skill.name, liquidDescription(skill)),
    CommandItem(
      group: 'Do',
      icon: LucideIcons.plus,
      label: 'New skill…',
      run: () async => newSkill(),
    ),
  ];
}
