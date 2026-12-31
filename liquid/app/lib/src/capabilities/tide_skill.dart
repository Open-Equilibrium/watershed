import '../rust/api/capability_sets.dart';
import '../workspace/section/section_links.dart' show pageLink;
import 'area_state.dart';

String _skillNameOf(String cli, Iterable<String> taken) {
  final bare = cli
      .replaceFirst(RegExp(r'\.[A-Za-z0-9]+$'), '')
      .toLowerCase()
      .replaceAll(RegExp('[^a-z0-9]+'), '-')
      .replaceAll(RegExp(r'^-+|-+$'), '');
  final wanted = bare.isEmpty
      ? 'cli'
      : bare.substring(0, bare.length.clamp(0, 60));
  var name = wanted;
  for (var n = 2; taken.contains(name); n++) {
    name = '$wanted-$n';
  }
  return name;
}

Future<void> makeSkillWithTide(
  CapabilitiesState caps,
  BridgeCliEntry cli,
) async {
  final ask = caps.workspace.askTide;
  final tree = caps.tree.value;
  if (ask == null || tree == null) return;
  final name = _skillNameOf(cli.name, [
    for (final skill in tree.skills) skill.name,
    for (final skill in tree.liquidSkills) skill.name,
  ]);
  final String skill;
  try {
    skill = await caps.newSkill(
      name,
      cli.description.isEmpty ? 'Runs ${cli.name}.' : cli.description,
    );
  } on Object catch (error) {
    caps.workspace.report('Liquid did not create this skill: $error');
    return;
  }
  await ask(
    'Write the skill [$name]($pageLink$skill) for the CLI “${cli.name}”. '
    'Agents run it as `${cli.command}`. Find out what it does before you '
    'write, then describe when to use it and how, and name '
    '${cli.name} in the text.',
  );
}
