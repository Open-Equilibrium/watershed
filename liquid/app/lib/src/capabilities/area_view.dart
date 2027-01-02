import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/config_ask.dart';
import '../controls.dart';
import '../session/session_state.dart';
import '../session/backend.dart';
import '../text.dart';
import '../pasted_keys/key_pastes.dart';
import '../rust/api/capabilities_area.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/page_view.dart';
import '../workspace/pending_values.dart';
import '../workspace/workspace_state.dart';
import 'area_header.dart';
import 'area_meta.dart';
import 'area_page.dart';
import 'area_state.dart';
import 'cli_page.dart';
import 'how_used.dart';
import 'set_page.dart';
import 'sets_popover.dart';
import '../finishing.dart';
import 'dialogs.dart';

const _propertyName = 88.0;

class const CapabilitiesContent({
  super.key,
  required final CapabilitiesState caps,
  final SessionState? session,
  final List<HostAgent> agents = const [],
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([
      caps.tree,
      caps.selected,
      caps.notes,
      caps.seams.changes,
    ]),
    builder: (context, _) {
      final open = caps.selected.value;
      if (open == pendingProposals) {
        final state = session;
        if (state == null) return const SizedBox.shrink();
        return ListView(
          children: [
            AreaHeader(
              caps: caps,
              crumbs: const ['Capabilities', 'Pending proposals'],
            ),
            if (state.hostAddresses.every((address) => !state.answers(address)))
              const Text('No connected agent hosts.'),
            for (final address in state.hostAddresses)
              if (state.hostOf(address) case final host?)
                _OnHost(
                  state,
                  host,
                  state.hostNameOf(address),
                  key: ObjectKey(host),
                ),
          ],
        );
      }
      if (caps.seams.firstOpen() case final screen?) return screen;
      final tree = caps.tree.value;
      if (tree == null) return const SizedBox.shrink();
      if (open == changedOnHosts) {
        return caps.seams.question?.call(agents) ?? const SizedBox.shrink();
      }
      if (tree.setOf(open) case final set?) {
        return SetPage(
          key: ValueKey(open),
          caps: caps,
          set: set,
          agents: agents,
        );
      }
      if (tree.cliOf(open) case final cli?) {
        return CliPage(
          key: ValueKey(open),
          caps: caps,
          cli: cli,
          agents: agents,
        );
      }
      final item = caps.find(open ?? '');
      if (item == null) {
        return Column(
          crossAxisAlignment: .stretch,
          children: [?caps.seams.hostLine()],
        );
      }
      if (!item.page) {
        return _CodeSurface(caps: caps, item: item, agents: agents);
      }
      final fresh = caps.fresh == item.id;
      caps.fresh = null;
      return WorkspacePage(
        key: ValueKey('capability ${item.id}'),
        state: caps.workspace,
        open: OpenPage(tree.area, item.id, fresh: fresh),
        agents: agents,
        header: (comments) => AreaHeader.item(context, caps, item, comments),
        meta: Column(
          crossAxisAlignment: .stretch,
          children: [
            _TitleRefusal(caps: caps, item: item),
            AreaMeta(caps: caps, item: item, agents: agents),
            if (item.kind != .skillPage) SetsBar(caps: caps, item: item),
            ?caps.seams.githubNotice(item.id),
            if (item.kind == .skill) ...[
              _Description(
                key: ValueKey('description ${item.id}'),
                caps: caps,
                skill: item.skill!,
              ),
              _Use(caps: caps, skill: item.skill!),
            ],
          ],
        ),
        rename: (name) => caps.retitle(item.id, name),
      );
    },
  );
}

class const _TitleRefusal({
  required final CapabilitiesState caps,
  required final CapabilityItem item,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: caps.titleRefusal,
    builder: (context, refusal, _) {
      if (refusal == null || refusal.item != item.id) {
        return const SizedBox.shrink();
      }
      return Padding(
        padding: const .only(top: WsMetrics.space2),
        child: Text(
          refusal.text,
          key: const Key('title refusal'),
          style: TextStyle(
            fontSize: WsMetrics.fsSmall,
            color: context.ws.danger,
          ),
        ),
      );
    },
  );
}

TextStyle _propertyStyle(WsPalette ws) => TextStyle(
  fontSize: WsMetrics.fsCompact,
  height: WsMetrics.lhCompact / WsMetrics.fsCompact,
  color: ws.textMuted,
);

class const _Description({
  super.key,
  required final CapabilitiesState caps,
  required final BridgeSkillEntry skill,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = _propertyStyle(ws);
    final pending = caps.workspace.pendingValues;
    final place = draftAt(skill.id, field: 'description');
    final draft = pending.drafts.where((d) => d.place == place).firstOrNull;
    return Padding(
      padding: const .only(top: WsMetrics.space3),
      child: Row(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space3,
        children: [
          SizedBox(
            width: _propertyName,
            child: Text('Description', style: style),
          ),
          Expanded(
            child: BlurEdit(
              finishing: caps.workspace.finishing,
              value: skill.description,
              draft: draft?.text,
              save: (text) async {
                final saved = await caps.setDescription(
                  skill.id,
                  oneLine(text),
                );
                pending.drafts.removeWhere((d) => d.place == place);
                if (!saved) {
                  pending.keep(
                    UnsentText(place, text, from: skill.description)
                      ..refusal = 'Liquid did not save the description.',
                  );
                }
                return saved;
              },
              builder: (text, focus) => WithoutKeys(
                builder: (keys) => TextField(
                  key: const Key('skill description'),
                  controller: text,
                  focusNode: focus,
                  maxLines: null,
                  style: style.copyWith(color: ws.text),
                  decoration: .collapsed(
                    hintText: 'What it does and when to use it',
                  ).copyWith(isDense: true),
                  inputFormatters: [keys],
                  contextMenuBuilder: keys.menu,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class const _Use({
  required final CapabilitiesState caps,
  required final BridgeSkillEntry skill,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .only(top: WsMetrics.space2),
    child: Row(
      spacing: WsMetrics.space3,
      children: [
        SizedBox(
          width: _propertyName,
          child: Text('How it’s used', style: _propertyStyle(context.ws)),
        ),
        Flexible(
          child: Segments<bool>(
            dense: true,
            options: [(false, whenNeeded), (true, calledWith(skill.name))],
            selected: skill.byName,
            onSelect: (byName) {
              if (byName != skill.byName) {
                unawaited(caps.setByName(skill.id, byName));
              }
            },
          ),
        ),
      ],
    ),
  );
}

class const _CodeSurface({
  required final CapabilitiesState caps,
  required final CapabilityItem item,
  required final List<HostAgent> agents,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final body = item.liquid == null
        ? caps.seams.codeEditor(item.id, item.fileName, agents)
        : SelectableText(
            item.text ?? '',
            style: codeStyle(context).copyWith(color: ws.text),
          );
    return AreaPage(
      header: .item(context, caps, item),
      title: item.title,
      children: [
        AreaMeta(caps: caps, item: item, agents: agents),
        if (item.inSets || (item.liquid != null && item.kind == .skill))
          SetsBar(caps: caps, item: item)
        else
          const SizedBox(height: WsMetrics.space4),
        ?body,
      ],
    );
  }
}

class const _OnHost(
  final SessionState session,
  final HostBackend host,
  final String name, {
  super.key,
}) extends StatefulWidget {
  @override
  State<_OnHost> createState() => _OnHostState();
}

class _OnHostState() extends State<_OnHost> {
  late var pending = widget.host.configurationProposals();

  void _refresh() {
    if (mounted) setState(() => pending = widget.host.configurationProposals());
  }

  @override
  Widget build(BuildContext context) => Center(
    child: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: readingWidth),
      child: FutureBuilder(
        future: pending,
        builder: (context, result) {
          final ready = result.connectionState == ConnectionState.done;
          final reviews = result.data;
          return Column(
            crossAxisAlignment: .stretch,
            children: [
              Wrap(
                alignment: .end,
                crossAxisAlignment: .center,
                children: [
                  if (!ready)
                    Text('Reading ${widget.name}…')
                  else if (result.hasError)
                    Text('${widget.name} · ${messageOf(result.error!)}')
                  else if (reviews!.isEmpty)
                    Text('No pending Skill proposals on ${widget.name}'),
                  if (ready) GhostButton(label: 'Refresh', onPressed: _refresh),
                ],
              ),
              if (ready && reviews != null)
                for (final proposal in reviews)
                  ConfigAsk(
                    widget.session,
                    widget.host,
                    widget.name,
                    proposal,
                    key: ValueKey((
                      proposal.number,
                      proposal.digest,
                      proposal.revision,
                    )),
                    refresh: _refresh,
                  ),
            ],
          );
        },
      ),
    ),
  );
}
