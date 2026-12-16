import '../rust/api/central_config.dart';

abstract interface class CentralConfig {
  Future<BridgeCentralConfig> read();
  Future<bool> proposeInstruction(String name, String text, String base);
  Future<bool> proposeSkill(String name, String text, String base);
}

class RustCentralConfig implements CentralConfig {
  const RustCentralConfig();

  @override
  Future<BridgeCentralConfig> read() => centralConfig();

  @override
  Future<bool> proposeInstruction(String name, String text, String base) =>
      centralConfigProposeInstruction(name: name, text: text, base: base);

  @override
  Future<bool> proposeSkill(String name, String text, String base) =>
      centralConfigProposeSkill(name: name, text: text, base: base);
}
