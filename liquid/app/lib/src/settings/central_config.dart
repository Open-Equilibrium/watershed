import '../rust/api/central_config.dart';

abstract interface class CentralConfig {
  Future<BridgeCentralConfig> read();
  Future<void> proposeInstruction(String name, String text);
  Future<void> proposeSkill(String name, String text);
}

class RustCentralConfig implements CentralConfig {
  const RustCentralConfig();

  @override
  Future<BridgeCentralConfig> read() => centralConfig();

  @override
  Future<void> proposeInstruction(String name, String text) =>
      centralConfigProposeInstruction(name: name, text: text);

  @override
  Future<void> proposeSkill(String name, String text) =>
      centralConfigProposeSkill(name: name, text: text);
}
