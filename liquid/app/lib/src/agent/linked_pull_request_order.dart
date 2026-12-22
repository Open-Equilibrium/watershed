import 'package:flutter/foundation.dart';

import '../rust/api/git.dart';
import 'pull_request_order.dart';

enum LinkedSort {
  ready('Merge readiness'),
  blocked('Blocked on me'),
  updated('Recently updated'),
  number('Number');

  const LinkedSort(this.label);
  final String label;
}

typedef LinkedLine = ({BridgeLinkedPullRequest link, int depth, int stack});

typedef LinkedChain = List<LinkedLine>;

String repositoryKey(BridgePullRequestKey key) =>
    '${key.host}/${key.repository}'.toLowerCase();

String _branch(BridgeLinkedPullRequest link, String name) =>
    '${repositoryKey(link.key)}:$name';

List<LinkedChain> linkedChains(List<BridgeLinkedPullRequest> links) {
  final heads = <String, BridgeLinkedPullRequest?>{};
  for (final link in links) {
    if (!link.read) continue;
    final head = _branch(link, link.pullRequest.head);
    heads[head] = heads.containsKey(head) ? null : link;
  }
  final above = <BridgeLinkedPullRequest, List<BridgeLinkedPullRequest>>{};
  final bases = <BridgeLinkedPullRequest>[];
  for (final link in links) {
    final below = link.read
        ? heads[_branch(link, link.pullRequest.base)]
        : null;
    if (below == null || below == link) {
      bases.add(link);
    } else {
      (above[below] ??= []).add(link);
    }
  }
  final placed = <BridgeLinkedPullRequest>{};
  LinkedChain chainFrom(BridgeLinkedPullRequest base) {
    final layers = <(BridgeLinkedPullRequest, int)>[];
    final pending = [(base, 0)];
    while (pending.isNotEmpty) {
      final (link, depth) = pending.removeLast();
      if (!placed.add(link)) continue;
      layers.add((link, depth));
      for (final next in (above[link] ?? const []).reversed) {
        pending.add((next, depth + 1));
      }
    }
    return [
      for (final (link, depth) in layers)
        (link: link, depth: depth, stack: layers.length),
    ];
  }

  return [
    for (final base in [...bases, ...links])
      if (!placed.contains(base)) chainFrom(base),
  ];
}

List<LinkedLine> sortLinkedChains(List<LinkedChain> chains, LinkedSort sort) {
  if (sort == LinkedSort.updated) return [for (final chain in chains) ...chain];
  int rankOf(LinkedLine line) => switch (sort) {
    LinkedSort.number => line.link.key.number,
    LinkedSort.blocked => authorPriority(line.link.pullRequest),
    _ => mergeReadiness(line.link.pullRequest),
  };
  final ranked = [
    for (final chain in chains)
      (
        chain: chain,
        repository: sort == LinkedSort.number
            ? repositoryKey(chain.first.link.key)
            : '',
        rank: chain.map(rankOf).reduce((a, b) => a < b ? a : b),
      ),
  ];
  mergeSort(
    ranked,
    compare: (a, b) {
      final byRepository = a.repository.compareTo(b.repository);
      return byRepository != 0 ? byRepository : a.rank.compareTo(b.rank);
    },
  );
  return [for (final entry in ranked) ...entry.chain];
}
