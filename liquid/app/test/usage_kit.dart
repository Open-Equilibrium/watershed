import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/usage.dart';

BridgeUsageBucket bucketOf({
  String day = '2026-12-08',
  String? hourStart,
  String provider = 'claude',
  String model = 'opus',
  String? path,
  int uncached = 0,
  int cached = 0,
  int cacheCreation = 0,
  int output = 0,
  int reasoning = 0,
  double cost = 0,
  double saved = 0,
  BridgeCategoryCost? parts,
  double fast = 0,
  double ultrafast = 0,
  double premium = 0,
  int records = 1,
  int unpriced = 0,
  int? unpricedTokens,
}) => BridgeUsageBucket(
  day: day,
  hourStart: hourStart,
  provider: provider,
  model: model,
  sourcePath: path,
  split: BridgeTokenSplit(
    uncached: uncached,
    cached: cached,
    cacheCreation: cacheCreation,
    output: output,
  ),
  reasoning: reasoning,
  costUsd: cost,
  cacheSavingsUsd: saved,
  categoryCost: parts,
  fastCostUsd: fast,
  ultrafastCostUsd: ultrafast,
  speedPremiumUsd: premium,
  records: records,
  unpricedRecords: unpriced,
  unpricedTokens: unpricedTokens,
);

BridgeUsageSource sourceOf({
  String provider = 'claude',
  String machine = 'laptop',
  String path = '/home/.claude',
  String? shown,
  String volume = 'v1',
  String? physical,
  String status = 'ok',
  int sessions = 1,
  int malformed = 0,
  String? message,
  bool refreshing = false,
}) => BridgeUsageSource(
  hostId: machine,
  provider: provider,
  homePath: path,
  shownPath: shown ?? path,
  volumeId: volume,
  physicalSourceId: physical,
  status: status,
  malformedRecords: malformed,
  distinctSessions: sessions,
  message: message,
  refreshing: refreshing,
);

BridgeUsageSummary summaryOf({
  List<BridgeUsageBucket> buckets = const [],
  List<BridgeUsageSource>? sources,
  int readAt = 1000,
  String? pricing,
  int? pricedAt,
  bool sharing = false,
  List<BridgeUsageAccessRequest> access = const [],
  String? accessProblem,
}) => BridgeUsageSummary(
  readAtMs: readAt,
  buckets: buckets,
  sources:
      sources ??
      [
        for (final provider in {for (final bucket in buckets) bucket.provider})
          sourceOf(provider: provider, path: '/home/.$provider'),
      ],
  pricingSource: pricing,
  pricedAtMs: pricedAt,
  chatgptSharing: sharing,
  accessRequests: access,
  accessProblem: accessProblem,
);

BridgeUsageAccessRequest accessOf(
  String driver, {
  String? instance,
  String? name,
}) => BridgeUsageAccessRequest(
  instance: instance ?? driver,
  driver: driver,
  name: name,
);

BridgeResetCredits creditsOf({
  required int available,
  int? expiresAt,
  List<BridgeResetCreditOption>? options,
  String? next,
}) => BridgeResetCredits(
  available: available,
  nextCreditId: next,
  nextExpiresAtMs: expiresAt,
  options: options,
);

BridgeProviderLimits limitsOf({
  String driver = 'claudeAgent',
  String instance = 'claude',
  String? name,
  String? email,
  String? plan,
  int? checkedAt,
  List<BridgeUsageWindow> windows = const [],
  String? notice,
  bool quiet = false,
  BridgeExternalUsage? external,
  BridgeResetCredits? credits,
  String? workspace,
  String? endpoint,
  BridgeLimitSource? source,
}) => BridgeProviderLimits(
  source: source,
  provider: name ?? instance,
  limits: BridgeUsageLimits(
    notice: notice,
    needsAccess: false,
    windows: windows,
  ),
  account: BridgeLimitsAccount(
    instance: instance,
    driver: driver,
    name: name,
    email: email,
    plan: plan,
    workspaceId: workspace,
    endpoint: endpoint,
    checkedAtMs: checkedAt,
    quiet: quiet,
    zeroSpendCap: false,
    external_: external,
    resetCredits: credits,
  ),
);

BridgeLimitSource hubOf({
  String id = 'team',
  String label = 'Team hub',
  String? origin = 'https://hub.example.com',
  String? account = 'one',
  bool failed = false,
  List<String>? models,
}) => BridgeLimitSource(
  id: id,
  kind: BridgeLimitSourceKind.cliProxy,
  label: label,
  origin: origin,
  endpoint: origin,
  failed: failed,
  account: account,
  models: models,
);

BridgeLimitSource quotaOf({
  String id = 'quota',
  String label = 'Quota page',
  String? endpoint = 'https://quota.example.com/v1',
  String? instance,
}) => BridgeLimitSource(
  id: id,
  kind: BridgeLimitSourceKind.http,
  label: label,
  origin: null,
  endpoint: endpoint,
  failed: false,
  account: 'team',
  instance: instance,
);
