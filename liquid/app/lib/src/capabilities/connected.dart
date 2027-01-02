import 'dart:async';

import 'package:flutter/material.dart';

import '../agent_hosts/agent_hosts.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/replica.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/workspace_state.dart';
import 'area_state.dart';
import 'check.dart';
import 'code_editor.dart';
import 'first_open.dart';
import 'foot.dart';
import 'github_notice.dart';
import 'host_part.dart';
import 'host_question.dart';
import 'server_editor.dart';
import 'sync.dart';
import 'tide_fix.dart';
import 'value_chips.dart';
import 'versions.dart';

class ConnectedCapabilities({
  required final WorkspaceState workspace,
  LiquidWorkspace? api,
  required final AgentHostsController hosts,
  required String folder,
  final VoidCallback? openAgentHosts,
  String Function(String? address)? machineOf,
}) {
  this : api = api ?? workspace.workspace {
    unkept = UnkeptCode(workspace);
    checks = CodeChecks(hosts: _checkHosts, unkept: unkept);
    sync = CapabilitiesSync(
      hosts: hosts,
      model: LiquidCapabilities(this.api, tree: () => state.tree.value),
      folder: folder,
      failed: _failed,
      checks: checks,
      notice: (text) => state.statusNotice(text),
      review: () => state.review(),
    );
    versions = ServerVersions(sync);
    state = CapabilitiesState(
      this.api,
      workspace,
      seams: CapabilitySeams(
        hostPart: (id) => _HostSide(
          checks: checks,
          sync: sync,
          itemId: id,
          part: HostPart(
            key: ValueKey('host part $id'),
            sync: sync,
            itemId: id,
            review: state.review,
            openAgentHosts: openAgentHosts,
          ),
        ),
        githubNotice: (id) =>
            (state.tree.value?.githubLinks.contains(id) ?? false)
            ? GithubNotice(
                links: hosts.links,
                hosts: [
                  for (final address in sync.followers)
                    if (sync.online(address))
                      (address: address, name: sync.nameOf(address)),
                ],
              )
            : null,
        changeCount: _changeCount,
        threadsWith: versions.threadsWith,
        sidebarFoot: () =>
            CapabilitiesFoot(sync: sync, openAgentHosts: openAgentHosts),
        firstOpen: () => switch (sync.firstOpen) {
          final page? => FirstOpenScreen(
            page: page,
            machineOf: machineOf,
            notice: state.statusNotice,
          ),
          null => null,
        },
        codeEditor: _editor,
        checkSlot: (id) => CheckSlot(checks: checks, item: id),
        hosts: () => [
          for (final address in sync.followers) sync.nameOf(address),
        ],
        hostLine: () => HostLine(
          sync: sync,
          review: state.review,
          openAgentHosts: openAgentHosts,
        ),
        question: (agents) => HostQuestionPage(
          caps: state,
          sync: sync,
          openAgentHosts: openAgentHosts,
          agents: agents,
        ),
        changes: .merge([sync, versions, unkept]),
      ),
    );
    sync.addListener(_synced);
    state.tree.addListener(sync.edited);
    state.selected.addListener(versions.look);
    unawaited(sync.start().catchError(_failed));
  }

  final LiquidWorkspace api;
  late final UnkeptCode unkept;
  late final CodeChecks checks;
  late final CapabilitiesSync sync;
  late final ServerVersions versions;
  late final CapabilitiesState state;
  final values = ValueNotifier<List<HostValueKeys>>(const []);

  void _failed(Object error) =>
      workspace.report('Liquid could not send the Capabilities: $error');

  List<CheckHost> _checkHosts() => [
    for (final address in sync.threadsFirst(sync.followers))
      if (hosts.links.environmentOf(address) case final environment?)
        CheckHost(
          sync.nameOf(address),
          (file, text, mcpServer) => hosts.links
              .host(address, environment)
              .capabilitiesCheck(file, text, mcpServer: mcpServer),
        ),
  ];

  void _synced() {
    values.value = [
      for (final address in sync.followers)
        if (sync.valuesOn(address) case final known?)
          HostValueKeys(sync.nameOf(address), known),
    ];
    if (sync.questions.isEmpty) state.reviewed();
  }

  BridgeCapabilityEntry? _server(String id) =>
      state.tree.value?.mcpServers.where((entry) => entry.id == id).firstOrNull;

  int _changeCount(String id) {
    final server = _server(id);
    return unkept.value.where((review) => review.code == id).length +
        (server != null && versions.of(server)?.args != null ? 1 : 0);
  }

  Widget _editor(String code, String fileName, List<HostAgent> agents) =>
      switch (_server(code)) {
        final server? => ServerEditor(
          key: ValueKey('server $code'),
          caps: state,
          server: server,
          versions: versions,
          checks: checks,
          unkept: unkept,
          values: values,
          json: _codeEditor(code, fileName, agents),
        ),
        null => _codeEditor(code, fileName, agents),
      };

  Widget _codeEditor(String code, String fileName, List<HostAgent> agents) =>
      CodeEditor(
        key: ValueKey('code $code'),
        documents: WorkspaceCodeDocuments(api),
        checks: checks,
        code: code,
        agents: agents,
        fileName: fileName,
        mcpServer: state.find(code)?.kind == .mcpServer,
        values: values,
        statusNotice: state.statusNotice,
        workspace: workspace,
        askTide: workspace.askTide,
        revision: state.find(code)?.edited?.at,
      );

  void dispose() {
    state.tree.removeListener(sync.edited);
    state.selected.removeListener(versions.look);
    versions.dispose();
    sync
      ..removeListener(_synced)
      ..dispose();
    state.dispose();
    checks.dispose();
    unkept.dispose();
    values.dispose();
  }
}

class const _HostSide({
  required final CodeChecks checks,
  required final CapabilitiesSync sync,
  required final String itemId,
  required final Widget part,
}) extends StatelessWidget {
  String? _reason() {
    if (checks.holdReason(itemId) case final own?) return own;
    final holder = sync.holdingFileOf(itemId);
    if (holder == null || holder == itemId) return null;
    return checks.holdReasonBy(
      holder,
      sync.displayName(holder).split('/').last,
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([checks, sync]),
    builder: (context, _) {
      final reason = _reason();
      if (reason == null) return part;
      final ws = context.ws;
      final style = TextStyle(
        color: ws.textMuted,
        fontSize: WsMetrics.fsCompact,
        height: WsMetrics.lhCompact / WsMetrics.fsCompact,
      );
      return Row(
        mainAxisSize: .min,
        children: [
          ExcludeSemantics(
            child: Padding(
              padding: const .only(right: WsMetrics.space2),
              child: Text('·', style: style.copyWith(color: ws.textFaint)),
            ),
          ),
          Flexible(
            child: Focus(
              child: Text(reason, key: const Key('held back'), style: style),
            ),
          ),
        ],
      );
    },
  );
}
