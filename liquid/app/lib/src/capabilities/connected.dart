import 'dart:async';

import 'package:flutter/material.dart';

import '../agent_hosts/agent_hosts.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/replica.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/workspace_state.dart';
import 'area_state.dart';
import 'check.dart';
import 'code_editor.dart';
import 'first_open.dart';
import 'foot.dart';
import 'host_part.dart';
import 'sync.dart';
import 'tide_fix.dart';
import 'value_chips.dart';

class ConnectedCapabilities {
  ConnectedCapabilities({
    required this.workspace,
    LiquidWorkspace? api,
    required this.hosts,
    required String folder,
    this.openAgentHosts,
    String Function(String? address)? machineOf,
  }) : api = api ?? workspace.workspace {
    unkept = UnkeptCode(workspace);
    checks = CodeChecks(hosts: _checkHosts, unkept: unkept);
    sync = CapabilitiesSync(
      hosts: hosts,
      model: LiquidCapabilities(this.api),
      folder: folder,
      heldBack: checks.isHeldBack,
      notice: (text) => state.statusNotice(text),
    );
    state = CapabilitiesState(
      this.api,
      workspace,
      seams: CapabilitySeams(
        hostPart: (id) => _HostSide(
          checks: checks,
          itemId: id,
          part: HostPart(
            key: ValueKey('host part $id'),
            sync: sync,
            itemId: id,
            openAgentHosts: openAgentHosts,
          ),
        ),
        rowMark: sync.rowMark,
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
        hostOnly: () => sync.hostOnly,
        changes: sync,
      ),
    );
    sync.addListener(_valuesChanged);
    state.tree.addListener(sync.edited);
    checks.addListener(sync.edited);
    unawaited(sync.start().catchError(_failed));
  }

  final WorkspaceState workspace;
  final LiquidWorkspace api;
  final AgentHostsController hosts;
  final VoidCallback? openAgentHosts;

  late final UnkeptCode unkept;
  late final CodeChecks checks;
  late final CapabilitiesSync sync;
  late final CapabilitiesState state;
  final values = ValueNotifier<List<HostValueKeys>>(const []);

  void _failed(Object error) =>
      workspace.report('Liquid could not send the Capabilities: $error');

  List<CheckHost> _checkHosts() {
    final threads = hosts.value.activeAddress;
    final following = sync.followers;
    return [
      for (final address in [
        if (following.contains(threads)) threads,
        for (final other in following)
          if (other != threads) other,
      ])
        if (sync.online(address))
          CheckHost(
            sync.nameOf(address),
            (file, text, mcpServer) =>
                hosts.links.check(address, file, text, mcpServer: mcpServer),
          ),
    ];
  }

  void _valuesChanged() => values.value = [
    for (final address in sync.followers)
      if (sync.valuesOn(address) case final known?)
        HostValueKeys(sync.nameOf(address), known),
  ];

  Widget _editor(String code, String fileName) => CodeEditor(
    key: ValueKey('code $code'),
    documents: WorkspaceCodeDocuments(api),
    checks: checks,
    code: code,
    fileName: fileName,
    mcpServer: state.find(code)?.kind == BridgeCapabilityKind.mcpServer,
    values: values,
    statusNotice: state.statusNotice,
    workspace: workspace,
    askTide: workspace.askTide,
    revision: state.find(code)?.edited?.at,
  );

  void dispose() {
    checks.removeListener(sync.edited);
    state.tree.removeListener(sync.edited);
    sync
      ..removeListener(_valuesChanged)
      ..dispose();
    state.dispose();
    checks.dispose();
    unkept.dispose();
    values.dispose();
  }
}

class _HostSide extends StatelessWidget {
  const _HostSide({
    required this.checks,
    required this.itemId,
    required this.part,
  });

  final CodeChecks checks;
  final String itemId;
  final Widget part;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: checks,
    builder: (context, _) {
      final reason = checks.holdReason(itemId);
      if (reason == null) return part;
      final ws = context.ws;
      final style = TextStyle(
        color: ws.textMuted,
        fontSize: WsMetrics.fsCompact,
        height: WsMetrics.lhCompact / WsMetrics.fsCompact,
      );
      return Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          ExcludeSemantics(
            child: Padding(
              padding: const EdgeInsets.only(right: WsMetrics.space2),
              child: Text('·', style: style.copyWith(color: ws.textFaint)),
            ),
          ),
          Focus(
            child: Text(reason, key: const Key('held back'), style: style),
          ),
        ],
      );
    },
  );
}
