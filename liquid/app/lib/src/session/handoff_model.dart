import 'package:flutter/foundation.dart';

import '../agent_hosts/agent_hosts.dart';
import '../rust/api/handoff.dart';
import 'backend.dart';

class HandoffModel extends ChangeNotifier {
  HandoffModel({
    required this.source,
    required this.root,
    required this.threadId,
    required this.sourceName,
    required this.targetHost,
  });

  final HostBackend source;
  final String root;
  final String threadId;
  final String sourceName;

  final Future<HostBackend> Function(String environment) targetHost;

  List<BridgeHandoffOption> _options = const [];
  String? _problem;
  bool _loaded = false;
  BridgeHandoffOption? _selected;
  BridgeProjectChoice? _project;
  ConfigurationChanges? _configuration;
  String? _configurationProblem;
  bool _bringConfiguration = false;
  bool _starting = false;
  int _selection = 0;

  List<BridgeHandoffOption> get options => _options;
  String? get problem => _problem;
  bool get loaded => _loaded;
  BridgeHandoffOption? get selected => _selected;
  BridgeProjectChoice? get project => _project;
  String? get configurationProblem => _configurationProblem;
  bool get starting => _starting;

  List<BridgeConfigChange> get differences =>
      _configuration?.changes ?? const [];

  bool get bringConfiguration => _bringConfiguration;
  set bringConfiguration(bool value) {
    _bringConfiguration = value;
    notifyListeners();
  }

  static bool disabled(BridgeHandoffOption option) =>
      option.reason != null && !option.projectSelectionRequired;

  bool get needsProject => _selected?.projectSelectionRequired ?? false;

  String? get projectId => _project?.id ?? _selected?.projectId;

  bool get canMove =>
      _selected != null && !_starting && (!needsProject || projectId != null);

  Future<void> load() async {
    try {
      _options = await source.handoffOptions(root, threadId);
      _selected = _options.where((option) => !disabled(option)).firstOrNull;
      _loaded = true;
      if (_selected case final chosen?) await _configure(chosen);
    } on Object catch (error) {
      _problem = messageOf(error);
      _loaded = true;
    }
    notifyListeners();
  }

  Future<void> select(BridgeHandoffOption option) async {
    if (disabled(option) || identical(option, _selected)) return;
    _selected = option;
    _project = null;
    _configuration = null;
    _configurationProblem = null;
    notifyListeners();
    await _configure(option);
    notifyListeners();
  }

  void pickProject(BridgeProjectChoice? project) {
    _project = project;
    notifyListeners();
  }

  Future<void> _configure(BridgeHandoffOption option) async {
    final turn = ++_selection;
    try {
      final target = await targetHost(option.environmentId);
      final changes = await target.configurationChanges(source);
      if (turn != _selection) return;
      _configuration = changes;
    } on Object catch (error) {
      if (turn != _selection) return;
      _configurationProblem = messageOf(error);
    }
  }

  Future<void> start() async {
    final option = _selected;
    if (option == null || !canMove) return;
    _starting = true;
    notifyListeners();
    try {
      final shown = _configuration;
      if (_bringConfiguration && shown != null && differences.isNotEmpty) {
        final target = await targetHost(option.environmentId);
        await target.bringConfiguration(source, shown);
      }
      await source.handoffStart(
        root,
        threadId,
        environment: option.environmentId,
        project: projectId,
      );
    } finally {
      _starting = false;
      notifyListeners();
    }
  }
}
