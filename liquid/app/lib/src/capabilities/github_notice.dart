import 'dart:async';

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/material.dart';

import '../agent_hosts/agent_hosts.dart';
import '../controls.dart';
import '../rust/api/github.dart';
import '../theme/tokens.g.dart';

typedef GithubHost = ({String? address, String name});

class GithubNotice extends StatefulWidget {
  const GithubNotice({super.key, required this.links, required this.hosts});

  final AgentHostLinks links;
  final List<GithubHost> hosts;

  @override
  State<GithubNotice> createState() => _GithubNoticeState();
}

class _GithubNoticeState extends State<GithubNotice> {
  List<String> _texts = const [];
  int _generation = 0;

  @override
  void initState() {
    super.initState();
    unawaited(_check());
  }

  @override
  void didUpdateWidget(GithubNotice old) {
    super.didUpdateWidget(old);
    if (old.links != widget.links || !listEquals(old.hosts, widget.hosts)) {
      unawaited(_check());
    }
  }

  Future<BridgeGitHubState?> _stateOf(String? address) async {
    try {
      return (await widget.links.githubStatus(address)).state;
    } on Object {
      return null;
    }
  }

  Future<void> _check() async {
    final generation = ++_generation;
    final texts = <String>[];
    for (final host in widget.hosts) {
      final reason = switch (await _stateOf(host.address)) {
        BridgeGitHubState.signedOut =>
          'Sign in with gh auth login on ${host.name}.',
        BridgeGitHubState.cliMissing =>
          'Install the GitHub CLI (gh) on ${host.name}.',
        _ => null,
      };
      if (reason != null) {
        texts.add('${host.name} can’t read GitHub links: $reason');
      }
    }
    if (!mounted || generation != _generation) return;
    setState(() => _texts = texts);
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      for (final text in _texts)
        Padding(
          padding: const EdgeInsets.only(top: WsMetrics.space3),
          child: WarningNotice(text),
        ),
    ],
  );
}
