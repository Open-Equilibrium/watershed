import 'dart:async';

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/material.dart';

import '../agent_hosts/agent_hosts.dart';
import '../controls.dart';
import '../rust/api/github.dart';
import '../theme/tokens.g.dart';
import '../held.dart';

typedef GithubHost = ({String? address, String name});

class const GithubNotice({
  super.key,
  required final AgentHostLinks links,
  required final List<GithubHost> hosts,
}) extends StatefulWidget {
  @override
  State<GithubNotice> createState() => _GithubNoticeState();
}

class _GithubNoticeState() extends State<GithubNotice> with Holds {
  late final _texts = hold('GitHub links', _check);

  @override
  void didUpdateWidget(GithubNotice old) {
    super.didUpdateWidget(old);
    if (old.links != widget.links || !listEquals(old.hosts, widget.hosts)) {
      unawaited(_texts.read());
    }
  }

  Future<BridgeGitHubState?> _stateOf(String? address) async {
    try {
      return (await widget.links.host(address).githubStatus()).state;
    } on Object {
      return null;
    }
  }

  Future<List<String>> _check() async {
    final texts = <String>[];
    for (final host in widget.hosts) {
      final reason = switch (await _stateOf(host.address)) {
        .signedOut => 'Sign in with gh auth login on ${host.name}.',
        .cliMissing => 'Install the GitHub CLI (gh) on ${host.name}.',
        _ => null,
      };
      if (reason != null) {
        texts.add('${host.name} can’t read GitHub links: $reason');
      }
    }
    return texts;
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    children: [
      for (final text in _texts.value ?? const <String>[])
        Padding(
          padding: const .only(top: WsMetrics.space3),
          child: WarningNotice(text),
        ),
    ],
  );
}
