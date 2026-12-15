import '../rust/api/central_config.dart';

abstract interface class CentralConfig {
  Future<BridgeCentralConfig> read();
  Future<int> proposeInstruction(String name, String text);
  Future<int> proposeSkill(String name, String text);
  Future<void> approve(int number);
}

class RustCentralConfig implements CentralConfig {
  const RustCentralConfig();

  @override
  Future<BridgeCentralConfig> read() => centralConfig();

  @override
  Future<int> proposeInstruction(String name, String text) =>
      centralConfigProposeInstruction(name: name, text: text);

  @override
  Future<int> proposeSkill(String name, String text) =>
      centralConfigProposeSkill(name: name, text: text);

  @override
  Future<void> approve(int number) => centralConfigApprove(number: number);
}
