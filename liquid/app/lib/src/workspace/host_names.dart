import '../agent_hosts/agent_hosts.dart' show thisMacName;
import 'workspace_state.dart';

typedef _Named = ({String id, String name, String address, bool linked});

String _plain(String name) =>
    name.trim().replaceAll(RegExp(r'\s+'), ' ').toLowerCase();

extension HostNames on WorkspaceState {
  List<_Named> get _named => [
    for (final host in agentWork.knownHosts.value.linked)
      (
        id: host.id,
        name: host.name,
        address: host.address,
        linked: host.linked,
      ),
    ...?rowAgents?.linkedHosts,
  ];

  String hostShown(
    String id,
    String name, {
    String? address,
    bool ended = false,
  }) {
    final named = _named;
    final own = named
        .where(
          (host) => host.id == id && host.address == (address ?? host.address),
        )
        .firstOrNull;
    final at = address ?? own?.address;
    final other =
        _plain(name) == _plain(thisMacName) ||
        (own != null && _plain(own.name) != _plain(name)) ||
        named.any(
          (host) => host.address != at && _plain(host.name) == _plain(name),
        );
    final notes = [
      if (other) at ?? id,
      if (ended && own != null && !own.linked) 'no longer linked',
    ];
    return notes.isEmpty ? name : '$name (${notes.join(', ')})';
  }
}
