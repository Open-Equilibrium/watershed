import '../rust/api/capabilities.dart';
import '../rust/api/github.dart';
import '../rust/api/thread_tools.dart';

abstract interface class HostCapabilities() {
  Future<BridgeGitHubStatus> githubStatus();

  Future<BridgeFollows?> capabilitiesFollows();

  Future<void> capabilitiesFollow(BridgeFollows follows);

  Future<BridgeApplyReport> capabilitiesApply(
    BridgeFollows follows,
    BridgeCapabilities desired,
    List<BridgeBlockReport> seen,
    List<BridgeBlock> leave,
  );

  Future<BridgeApplyReport> capabilitiesCompare(
    String workspace,
    BridgeCapabilities desired,
  );

  Future<BridgeCapabilities> capabilitiesCurrent();

  Future<BridgeFollowedSets> capabilitiesSets();

  Future<BridgeVersions> capabilitiesVersions();

  Future<List<BridgeServerTools>> capabilitiesServerTools();

  Future<BridgeServerTools> capabilitiesLookUpTools(String server);

  Future<void> capabilitiesSetVersionCheck(bool enabled);

  Future<List<String>> capabilitiesFixVersion(String server);

  Future<Map<String, int>> capabilitiesSetThreads();

  Future<BridgeCheck> capabilitiesCheck(
    String file,
    String text, {
    required bool mcpServer,
  });
}
