import '../workspace/command_center.dart' show CommandFind;
import '../theme/icons.dart';
import 'area_state.dart';
import 'glyphs.dart';

final _word = RegExp(r'^(prompt|command)s?$', caseSensitive: false);

List<CommandFind> skillFinds(
  CapabilitiesState caps,
  String typed, {
  required void Function(String id) open,
  required void Function() newSkill,
}) {
  final tree = caps.tree.value;
  if (tree == null || !_word.hasMatch(typed.trim())) return const [];
  final notes = caps.notes.value;
  final own = [
    for (final called in [true, false])
      for (final skill in tree.skills)
        if (notes.called.contains(skill.name) == called) skill,
  ];
  CommandFind find(String id, String label, String? detail) => (
    group: 'Skills',
    icon: CapabilityGlyphs.skill,
    label: label,
    detail: detail,
    run: () async => open(id),
  );
  return [
    for (final skill in own)
      find(skill.id, notes.shown(skill.name), skill.description),
    for (final skill in tree.liquidSkills)
      find(liquidId(skill.name), skill.name, liquidDescription(skill)),
    (
      group: 'Do',
      icon: LucideIcons.plus,
      label: 'New skill…',
      detail: null,
      run: () async => newSkill(),
    ),
  ];
}
