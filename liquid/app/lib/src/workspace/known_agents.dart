import 'dart:async';

import 'package:flutter/widgets.dart';

import '../rust/third_party/liquid_core.dart';
import '../rust/api/comment.dart';
import '../rust/api/replica.dart';
import '../session/session_state.dart';
import 'same_content.dart';

class KnownAgents(final LiquidWorkspace _workspace, final SessionState _session)
    extends ChangeNotifier {
  this {
    _session.agents.list.addListener(_follow);
    _saving = _load();
    _follow();
  }

  BridgeKnownAgents? _known;
  late Future<void> _saving;
  var _loaded = false;
  var _disposed = false;

  List<String> unknownIn(TextEditingValue written) {
    if (!_loaded) return const [];
    final known = [...?value?.agents.map((agent) => agent.name)];
    final end = written.selection.isCollapsed ? written.selection.end : -1;
    final before = end < 0 ? '' : written.text.substring(0, end);
    return [
      for (final name in mentionedNames(text: written.text))
        if (!known.contains(name) &&
            !(before.endsWith('@$name') &&
                known.any((agent) => agent.startsWith(name))))
          name,
    ];
  }

  BridgeKnownAgents? get value => _listed ?? _known;

  BridgeKnownAgents? get _listed {
    final host = _session.environmentOf(null);
    final agents = host == null ? null : _session.agents.listedOn(host);
    if (agents == null) return null;
    return BridgeKnownAgents(
      host: host!,
      hostName: _session.hostNameOf(null),
      agents: [
        for (final agent in agents)
          if (agent.named) NamedAgent(id: agent.id, name: agent.name),
      ],
    );
  }

  Future<void> _load() async {
    final known = await _workspace.knownAgents();
    if (_disposed) return;
    _known = known;
    _loaded = true;
    notifyListeners();
  }

  void _follow() => unawaited(save().onError((_, _) {}));

  Future<void> save() => _saving = _saving.onError((_, _) {}).then((_) async {
    if (!_loaded) await _load();
    final listed = _listed;
    if (_disposed || listed == null || sameContent(listed, _known)) return;
    await _workspace.knowAgents(agents: listed);
    if (_disposed) return;
    _known = listed;
    notifyListeners();
  });

  @override
  void dispose() {
    _disposed = true;
    _session.agents.list.removeListener(_follow);
    super.dispose();
  }
}
