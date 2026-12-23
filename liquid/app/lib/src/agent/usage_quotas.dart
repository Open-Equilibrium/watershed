import '../rust/api/usage.dart';
import 'usage_limits.dart';
import 'usage_sources.dart';

typedef QuotaSource = ({
  String key,
  String label,
  List<BridgeProviderLimits> accounts,
});

List<QuotaSource> quotaSources(List<HostLimits> hosts) {
  final read = <String, ({int at, String label, Set<String> hosts})>{};
  final accounts = <String, List<BridgeProviderLimits>>{};
  for (final host in hosts) {
    final bySource = <String, List<BridgeProviderLimits>>{};
    for (final entry in host.limits) {
      if (ofSourceAccount(entry) && !ofHub(entry)) {
        (bySource[entry.source!.id] ??= []).add(entry);
      }
    }
    for (final entries in bySource.values) {
      final source = entries.first.source!;
      final key = sourceIdentity(host.host, source);
      final at = entries.first.account?.checkedAtMs ?? 0;
      final had = read[key];
      final fresher = had == null || at > had.at;
      read[key] = (
        at: fresher ? at : had.at,
        label: fresher ? source.label : had.label,
        hosts: {...?had?.hosts, host.label},
      );
      if (fresher) accounts[key] = entries;
    }
  }
  return [
    for (final MapEntry(:key, value: source) in read.entries)
      (
        key: key,
        label: hosts.length > 1 && source.hosts.length == 1
            ? '${source.hosts.single} · ${source.label}'
            : source.label,
        accounts: accounts[key]!,
      ),
  ];
}
