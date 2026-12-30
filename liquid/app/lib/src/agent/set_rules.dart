import '../rust/api/session.dart';
import '../rust/api/thread_tools.dart';
import '../session/model_names.dart';
import '../session/session_state.dart' show setNamed;

const setClosed = 'The set can change once the current work finishes.';

const setHeld = 'The set can change once no message is queued.';

String? providerNote(List<BridgeProvider> providers, String? instance) {
  if (instance == null || sharesHome(providers, instance)) return null;
  final provider = providerOf(providers, instance);
  final name = provider?.name ?? instance;
  final driver = provider?.driver ?? instance;
  if (driver == 'pi' || driver == 'muse') {
    return '$name gets no skills or MCP servers from a set.';
  }
  return [
    '$name doesn’t get these skills; Claude Code and Codex do.',
    if (driver == 'opencode')
      'An $name server set by URL gets no MCP servers either.',
  ].join(' ');
}

bool sharesHome(List<BridgeProvider> providers, String instance) => const {
  'claudeAgent',
  'codex',
}.contains(providerOf(providers, instance)?.driver ?? instance);

String setName(BridgeHostSets sets, String? id) =>
    setNamed(sets, id)?.name ?? 'No set';
