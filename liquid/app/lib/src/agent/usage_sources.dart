import '../rust/api/usage.dart';
import '../rust/third_party/meta_harness_core.dart';

bool ofHub(BridgeProviderLimits entry) => entry.source?.kind == .cliProxy;

bool ofSourceAccount(BridgeProviderLimits entry) =>
    entry.source?.account != null;

bool _local(String endpoint) {
  final host = Uri.tryParse(endpoint)?.host.toLowerCase() ?? '';
  return host.isEmpty ||
      host == 'localhost' ||
      RegExp(
        r'\.localhost\.*$|^127\.|^0\.0\.0\.0$|^::1?$|^::ffff:(?:127\.|7f[\da-f]{2}:)',
      ).hasMatch(host);
}

String sourceIdentity(String? host, LimitSource source) =>
    switch (source.endpoint) {
      final endpoint? when !_local(endpoint) => endpoint,
      _ => '$host:${source.id}',
    };

Set<String> hubsOf(BridgeProviderLimits? own, List<BridgeProviderLimits> all) {
  final endpoint = own?.account?.endpoint;
  return {
    if (endpoint != null)
      for (final entry in all)
        if (ofHub(entry) && entry.source!.origin == endpoint) entry.source!.id,
  };
}

bool Function(BridgeProviderLimits entry) hubRoutes(
  List<BridgeProviderLimits> accounts,
  String driver,
  String? model,
) {
  bool lists(BridgeProviderLimits entry, String? slug) =>
      slug != null && (entry.source!.models?.contains(slug) ?? false);
  final full = model?.replaceFirst(
    RegExp(r'\[1m\]$', caseSensitive: false),
    '',
  );
  final base = full?.replaceFirst(RegExp(r'\([^)]*\)$'), '');
  final slug = accounts.any((entry) => lists(entry, base)) ? base : full;
  final serving = {
    for (final entry in accounts)
      if (lists(entry, slug)) entry.account!.driver,
  };
  if (serving.isEmpty) {
    return (entry) =>
        entry.account!.driver == driver &&
        !(entry.source!.models?.isEmpty ?? false);
  }
  return (entry) => entry.source!.models == null
      ? serving.contains(entry.account!.driver) ||
            entry.account!.driver == driver
      : lists(entry, slug);
}

List<BridgeProviderLimits> hubAccounts(
  List<BridgeProviderLimits> all, [
  Set<String>? hubs,
]) => [
  for (final entry in all)
    if (ofHub(entry) &&
        ofSourceAccount(entry) &&
        (hubs?.contains(entry.source!.id) ?? true))
      entry,
];

String hubAccountLabel(BridgeProviderLimits entry) =>
    entry.source!.account == null
    ? entry.source!.label
    : '${entry.source!.label} · ${entry.provider}';
