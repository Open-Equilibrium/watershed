import 'package:flutter/foundation.dart';

import '../rust/api/thread_tools.dart';

Set<String> _members(
  List<String> names,
  List<BridgeSetEntry> entries,
  Set<String> alive,
) => {
  for (final entry in entries)
    if (names.contains(entry.name) && alive.contains(entry.id)) entry.id,
};

Map<String, String> _limits(
  BridgeHostSet set,
  List<BridgeSetEntry> servers,
  Set<String> alive,
) {
  final ids = {for (final entry in servers) entry.name: entry.id};
  return {
    for (final choice in set.tools)
      if (ids[choice.server] case final id? when alive.contains(id))
        id: [
          choice.mode.name,
          ...[for (final tool in choice.tools) '${tool.name}=${tool.enabled}']
            ..sort(),
        ].join('\n'),
  };
}

int setChanges(BridgeHostSets? held, BridgeHostSets? wanted) {
  final before = {
    for (final set in held?.sets ?? <BridgeHostSet>[]) set.id: set,
  };
  final after = {
    for (final set in wanted?.sets ?? <BridgeHostSet>[]) set.id: set,
  };
  Set<String> ids(List<BridgeSetEntry>? entries) => {
    for (final entry in entries ?? const <BridgeSetEntry>[]) entry.id,
  };
  final skills = ids(wanted?.skills);
  final servers = ids(wanted?.servers);
  bool same(BridgeHostSet a, BridgeHostSet b) =>
      a.name == b.name &&
      setEquals(
        _members(a.skills, held!.skills, skills),
        _members(b.skills, wanted!.skills, skills),
      ) &&
      setEquals(
        _members(a.servers, held.servers, servers),
        _members(b.servers, wanted.servers, servers),
      ) &&
      mapEquals(
        _limits(a, held.servers, servers),
        _limits(b, wanted.servers, servers),
      );
  var changes = before.keys.where((id) => !after.containsKey(id)).length;
  for (final MapEntry(:key, :value) in after.entries) {
    final old = before[key];
    if (old == null || !same(old, value)) changes++;
  }
  final standard = held?.defaultSet;
  final gone = standard != null && !after.containsKey(standard);
  if (wanted?.defaultSet != (gone ? null : standard)) changes++;
  return changes;
}
