import '../addressed_text.dart';
import '../text.dart' show thisMacName;
import 'workspace_state.dart';

typedef _Named = ({String id, String name, String address, bool linked});

const _shortName = 40;

final _quotes = RegExp('["“”„‟]');

String _shown(String name) =>
    withoutMarks(name)
        .replaceAll(_quotes, '')
        .trim()
        .replaceAll(RegExp(r'\s+'), ' ');

String _plain(String name) => _shown(name).toLowerCase();

String _short(String name) => name.runes.length <= _shortName
    ? name
    : '${String.fromCharCodes(name.runes.take(_shortName))}…';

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
    final (shown, plain) = (_shown(name), _plain(name));
    bool names(String other) => other.isNotEmpty && plain.contains(other);
    final doubtful =
        plain.endsWith(')') ||
        names(_plain(thisMacName)) ||
        (own != null && _plain(own.name) != plain) ||
        named.any(
          (host) =>
              host.address != at &&
              (names(_plain(host.name)) || names(_plain(host.address))),
        );
    final host = shown.isEmpty
        ? (at == null ? 'host ID ${hostIdMark(id)}' : addressMark(at))
        : doubtful
        ? '“${_short(shown)}” ${at == null ? 'with host ID ${hostIdMark(id)}' : 'at ${addressMark(at)}'}'
        : shown;
    return ended && own != null && !own.linked
        ? '$host (no longer linked)'
        : host;
  }
}
