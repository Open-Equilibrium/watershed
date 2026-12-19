import '../rust/api/capabilities.dart';
import '../rust/api/history.dart';

enum BridgeCapabilityKind {
  instruction,
  skill,
  skillPage,
  skillCode,
  mcpServer,
}

class BridgeCapabilityEdit {
  const BridgeCapabilityEdit({required this.actor, required this.at});

  final BridgeActor actor;
  final int at;
}

class BridgeCapabilityEntry {
  const BridgeCapabilityEntry({
    required this.id,
    required this.kind,
    required this.name,
    this.edited,
  });

  final String id;
  final BridgeCapabilityKind kind;
  final String name;
  final BridgeCapabilityEdit? edited;
}

class BridgeSkillEntry {
  const BridgeSkillEntry({
    required this.id,
    required this.name,
    required this.description,
    this.edited,
    required this.files,
  });

  final String id;
  final String name;
  final String description;
  final BridgeCapabilityEdit? edited;
  final List<BridgeCapabilityEntry> files;
}

class BridgeCapabilityTree {
  const BridgeCapabilityTree({
    required this.area,
    required this.instructions,
    required this.skills,
    required this.mcpServers,
    required this.liquidSkills,
  });

  final String area;
  final List<BridgeCapabilityEntry> instructions;
  final List<BridgeSkillEntry> skills;
  final List<BridgeCapabilityEntry> mcpServers;
  final List<BridgeSkill> liquidSkills;
}

abstract interface class CapabilitiesApi {
  Future<BridgeCapabilityTree> capabilities();

  Future<String> capabilitiesNewInstruction({String? id});

  Future<String> capabilitiesNewSkill({
    required String name,
    required String description,
    String? id,
  });

  Future<String> capabilitiesAddSkillFile({
    required String skill,
    required String path,
    String? id,
  });

  Future<String> capabilitiesNewMcpServer({
    required String name,
    required bool url,
    String? id,
  });

  Future<void> capabilitiesRename({required String item, required String name});

  Future<void> capabilitiesDelete({required String item});

  Future<String> capabilitiesCodeText({required String code});

  Future<void> capabilitiesSetCodeText({
    required String code,
    required String text,
  });

  Future<void> capabilitiesSetDescription({
    required String skill,
    required String description,
  });
}
