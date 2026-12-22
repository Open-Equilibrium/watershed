import '../rust/api/capability_sets.dart';
import '../rust/api/thread_tools.dart';

class ServerChoice {
  ServerChoice(this.server, BridgeToolChoice? held, [this.known])
    : mode = held?.mode ?? BridgeToolMode.all,
      _switches = {
        for (final tool in held?.tools ?? const <BridgeToolSwitch>[])
          tool.name: tool.enabled,
      };

  final String server;
  final BridgeToolMode mode;
  final List<BridgeServerTool>? known;
  final Map<String, bool> _switches;

  bool on(BridgeServerTool tool) => switch (mode) {
    BridgeToolMode.all => true,
    BridgeToolMode.readOnly => tool.reads,
    BridgeToolMode.selected => _switches[tool.name] ?? false,
  };

  bool isNew(BridgeServerTool tool) =>
      mode == BridgeToolMode.selected && !_switches.containsKey(tool.name);

  String get note {
    final known = this.known;
    if (mode == BridgeToolMode.all) return 'all tools';
    if (mode == BridgeToolMode.readOnly && known == null) return 'read only';
    final (given, of) = known == null
        ? (_switches.values.where((on) => on).length, _switches.length)
        : (known.where(on).length, known.length);
    final fresh = known?.where(isNew).length ?? 0;
    return [
      if (mode == BridgeToolMode.readOnly) 'read only',
      '$given of $of ${of == 1 ? 'tool' : 'tools'}',
      if (fresh > 0) '$fresh new',
    ].join(' · ');
  }

  BridgeToolChoice withMode(BridgeToolMode mode) => BridgeToolChoice(
    server: server,
    mode: mode,
    tools: mode == BridgeToolMode.selected ? _listed(const {}) : const [],
  );

  BridgeToolChoice withTool(String tool, bool on) => BridgeToolChoice(
    server: server,
    mode: BridgeToolMode.selected,
    tools: _listed({tool: on}),
  );

  List<BridgeToolSwitch> _listed(Map<String, bool> changed) => [
    for (final MapEntry(:key, :value) in {
      ..._switches,
      for (final tool in known ?? const <BridgeServerTool>[])
        tool.name: on(tool),
      ...changed,
    }.entries)
      BridgeToolSwitch(name: key, enabled: value),
  ];
}
