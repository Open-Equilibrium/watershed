import '../rust/api/session.dart';
import '../rust/api/thread_tools.dart';
import '../session/session_state.dart' show setNamed;

const setClosed = 'The set can change once the current work finishes.';

const setHeld = 'The set can change once no message is queued.';

String? providerNote(
  List<BridgeProvider> providers,
  String? instance,
  BridgeHostSets? sets,
) {
  if (instance == null || sharesHome(providers, instance)) return null;
  final provider = _providerOf(providers, instance);
  final name = provider?.name ?? instance;
  final driver = provider?.driver ?? instance;
  if (driver == 'pi' || driver == 'muse') {
    return '$name gets no skills or MCP servers from a set.';
  }
  return [
    '$name doesn’t get these skills; Claude Code and Codex do.',
    if (driver == 'opencode')
      'An $name server set by URL gets no MCP servers either.',
    ?_limitedNote(name, driver, sets),
  ].join(' ');
}

String? _limitedNote(String provider, String driver, BridgeHostSets? sets) {
  final limited = {
    for (final set in sets?.sets ?? const <BridgeHostSet>[])
      for (final choice in set.tools) choice.server,
  }.toList()..sort();
  if (limited.isEmpty) return null;
  final silent = const {'cursor', 'opencode'}.contains(driver);
  final one = limited.length == 1;
  final off = !silent
      ? 'may be off'
      : one
      ? 'is off'
      : 'are off';
  return '${limited.join(', ')} $off here while a set limits '
      '${one ? 'its' : 'their'} tools, as $provider '
      '${silent ? 'doesn’t' : 'may not'} say which thread asks.';
}

BridgeProvider? _providerOf(List<BridgeProvider> providers, String instance) =>
    providers.where((provider) => provider.instance == instance).firstOrNull;

bool sharesHome(List<BridgeProvider> providers, String instance) => const {
  'claudeAgent',
  'codex',
}.contains(_providerOf(providers, instance)?.driver ?? instance);

String setName(BridgeHostSets sets, String? id) =>
    setNamed(sets, id)?.name ?? 'No set';
