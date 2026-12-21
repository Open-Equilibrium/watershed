import 'dart:async';

import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/session.dart';
import '../rust/api/thread_tools.dart';
import '../session/agents_state.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'adjust_tools.dart';
import 'session_card_layout.dart';
import 'session_card_rows.dart';
import 'permissions_menu.dart' show StartChip;

const setClosed = 'The set can change once the current work finishes.';
const customTools = 'This thread has its own tools and follows no set.';

const _applies = 'Applies from the next message.';
const _menuWidth = 368.0;

String changesText(int changes) =>
    changes == 1 ? '1 change' : '$changes changes';

String? providerNote(List<BridgeProvider> providers, String? instance) {
  if (instance == null || sharesHome(providers, instance)) return null;
  final provider = _providerOf(providers, instance);
  final name = provider?.name ?? instance;
  final driver = provider?.driver ?? instance;
  if (driver == 'pi' || driver == 'muse') {
    return '$name gets no skills or MCP servers from a set.';
  }
  return [
    '$name doesn’t get these skills; Claude Code and Codex do.',
    if (driver == 'opencode')
      'An $name server set by URL gets no MCP servers either.',
  ].join(' ');
}

BridgeProvider? _providerOf(List<BridgeProvider> providers, String instance) =>
    providers.where((provider) => provider.instance == instance).firstOrNull;

bool sharesHome(List<BridgeProvider> providers, String instance) => const {
  'claudeAgent',
  'codex',
}.contains(_providerOf(providers, instance)?.driver ?? instance);

String setName(BridgeHostSets sets, String? id) =>
    setNamed(sets, id)?.name ?? 'No set';

List<MenuEntry> _setEntries({
  required BridgeHostSets sets,
  required bool Function(String? id) current,
  required String caption,
  required void Function(String? id)? onPick,
  HostAgent? agent,
}) {
  MenuRow row(String? id, String name, {IconData? icon, String detail = ''}) {
    final checked = current(id);
    return MenuRow.custom(
      key: Key('set $name'),
      checked: checked,
      leading: _Glyph(icon),
      onTap: onPick == null ? null : () => onPick(id),
      child: _SetLabel(
        name: name,
        detail: detail,
        checked: checked,
        wideDetail: id == null,
      ),
    );
  }

  return [
    const MenuHeading('Capability set'),
    for (final set in sets.sets)
      row(
        set.id,
        set.name,
        icon: LucideIcons.layers,
        detail: agent != null && set.id == agent.agent.setId
            ? '${agent.title}’s default'
            : set.id == sets.defaultSet
            ? 'Default'
            : '',
      ),
    if (sets.sets.isNotEmpty) const MenuDivider(),
    row(null, 'No set', detail: 'Instructions and Liquid’s skills only'),
    const MenuDivider(),
    MenuWidget(_Caption(caption)),
  ];
}

class _Glyph extends StatelessWidget {
  const _Glyph(this.icon);

  final IconData? icon;

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: WsMetrics.iconMd,
    child: icon == null
        ? null
        : Icon(icon, size: WsMetrics.iconMd, color: context.ws.textMuted),
  );
}

class _SetLabel extends StatelessWidget {
  const _SetLabel({
    required this.name,
    required this.detail,
    required this.checked,
    required this.wideDetail,
  });

  final String name;
  final String detail;
  final bool wideDetail;
  final bool checked;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final title = Text(
      name,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
    );
    final note = Text(
      detail,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      textAlign: TextAlign.end,
      style: TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textFaint),
    );
    return Semantics(
      label: detail.isEmpty ? name : '$name, $detail',
      checked: checked,
      inMutuallyExclusiveGroup: true,
      child: ExcludeSemantics(
        child: Padding(
          padding: EdgeInsets.only(
            right: checked ? 0 : menuInset + WsMetrics.iconMd,
          ),
          child: Row(
            spacing: menuInset,
            children: wideDetail
                ? [title, Expanded(child: note)]
                : [
                    Expanded(child: title),
                    ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 150),
                      child: note,
                    ),
                  ],
          ),
        ),
      ),
    );
  }
}

class _Caption extends StatelessWidget {
  const _Caption(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      menuInset,
      WsMetrics.space1,
      menuInset,
      WsMetrics.space2,
    ),
    child: Text(
      text,
      style: TextStyle(
        fontSize: WsMetrics.fsSmall,
        height: WsMetrics.lhSmallDense / WsMetrics.fsSmall,
        color: context.ws.textFaint,
      ),
    ),
  );
}

class SetPicker extends StatefulWidget {
  SetPicker({
    required this.state,
    required this.thread,
    required this.iconOnly,
    required this.maxWidth,
  }) : super(key: ObjectKey(thread));

  final SessionState state;
  final ThreadSession thread;
  final bool iconOnly;
  final double maxWidth;

  @override
  State<SetPicker> createState() => _SetPickerState();
}

class _SetPickerState extends State<SetPicker> {
  final _tip = GlobalKey<TooltipState>();
  late final _changes = Listenable.merge([
    widget.thread.tools,
    widget.thread.status,
    widget.thread.starting,
    widget.thread.model,
    widget.thread.providers,
    widget.state.agents.composing,
    widget.state.agents.list,
  ]);

  ThreadTools get _tools => widget.thread.tools;

  void _explain() => _tip.currentState?.ensureTooltipVisible();

  List<MenuEntry> _entries(ValueChanged<VoidCallback> choose) {
    final (sets, shown) = (_tools.sets, _tools.shown);
    if (sets == null || shown == null) return const [];
    final custom = shown.kind == BridgeThreadSetKind.custom;
    final entries = _setEntries(
      sets: sets,
      current: (id) => !custom && id == shown.setId,
      agent: widget.state.agents.hostedOf(widget.thread),
      onPick: _tools.closed
          ? null
          : (id) => choose(() {
              if (custom || id != shown.setId) unawaited(_tools.pick(id));
            }),
      caption: [
        ?providerNote(
          widget.thread.providers.value,
          widget.thread.model.value?.instance,
        ),
        if (custom) customTools,
        if (shown.pending)
          'A change to ${setName(sets, shown.setId)} waits until the current '
              'work finishes.',
        _tools.closed ? setClosed : _applies,
      ].join('\n'),
    );
    if (_tools.adjustable) {
      entries.insertAll(entries.length - 1, [
        MenuRow(
          icon: LucideIcons.slidersHorizontal,
          label: 'Adjust for this thread…',
          onTap: _tools.closed
              ? null
              : () => choose(
                  () => showAdjustTools(context, widget.state, widget.thread),
                ),
        ),
        const MenuDivider(),
      ]);
    }
    return entries;
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _changes,
    builder: (context, _) {
      final (sets, shown) = (_tools.sets, _tools.shown);
      if (sets == null || shown == null) return const SizedBox.shrink();
      final closed = _tools.closed;
      final custom = shown.kind == BridgeThreadSetKind.custom;
      final name = custom ? 'Custom' : setName(sets, shown.setId);
      final count = custom
          ? 0
          : shown.changes.skills.length + shown.changes.servers.length;
      final label =
          'Capability set: $name${count == 0 ? '' : ', ${changesText(count)}'}';
      return MenuButton<VoidCallback>(
        above: true,
        end: true,
        fromChecked: true,
        width: _menuWidth,
        listenable: _changes,
        onOpen: () => unawaited(_tools.read()),
        onSelected: (run) => run(),
        entries: _entries,
        trigger: (open) => Semantics(
          key: const Key('capability set'),
          container: true,
          button: true,
          enabled: !closed,
          label: label,
          child: Tooltip(
            key: _tip,
            message: closed ? setClosed : label,
            excludeFromSemantics: !closed,
            child: InkWell(
              borderRadius: BorderRadius.circular(WsMetrics.radiusRound),
              focusColor: context.ws.glassHighlightRim,
              onFocusChange: (focused) {
                if (closed && focused) _explain();
                if (!focused) Tooltip.dismissAllToolTips();
              },
              onTap: closed ? _explain : open,
              child: ExcludeSemantics(
                child: ConstrainedBox(
                  constraints: BoxConstraints(maxWidth: widget.maxWidth),
                  child: Opacity(
                    opacity: closed ? 0.5 : 1,
                    child: StartChip(
                      icon: shown.pending
                          ? LucideIcons.clock
                          : LucideIcons.layers,
                      label: name,
                      iconOnly: widget.iconOnly,
                      bare: true,
                      menu: !widget.iconOnly,
                      suffix: count == 0 || widget.iconOnly
                          ? null
                          : Text(
                              '· ${changesText(count)}',
                              maxLines: 1,
                              style: TextStyle(
                                color: context.ws.textFaint,
                                fontSize: WsMetrics.fsCompact,
                              ),
                            ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
    },
  );
}

class AgentSetRow extends StatelessWidget {
  const AgentSetRow({super.key, required this.state, required this.hosted});

  final SessionState state;
  final HostAgent hosted;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final thread = state.thread;
    final sets = thread.tools.sets;
    if (sets == null) return const SizedBox.shrink();
    final agent = hosted.agent;
    TextStyle small(Color color) =>
        TextStyle(color: color, fontSize: WsMetrics.fsSmall);
    return MenuButton<String?>(
      end: true,
      fromChecked: true,
      width: _menuWidth,
      group: cardTapGroup,
      listenable: Listenable.merge([thread.tools, thread.status]),
      onOpen: () => unawaited(thread.tools.read()),
      onSelected: (set) {
        if (set != agent.setId) {
          unawaited(
            state.agents.update(
              hosted,
              'change the capability set',
              choice: choiceOfSet(set),
            ),
          );
        }
      },
      entries: (choose) {
        final closed = thread.tools.closed && thread.key.thread == agent.thread;
        return _setEntries(
          sets: thread.tools.sets ?? sets,
          current: (id) => id == agent.setId,
          onPick: closed ? null : choose,
          caption: [
            ?providerNote(thread.providers.value, agent.model.instance),
            closed
                ? setClosed
                : 'Applies to ${hosted.title} from the next message.',
          ].join('\n'),
        );
      },
      trigger: (open) => CardRow(
        key: const Key('agent capability set'),
        onTap: open,
        children: [
          Expanded(
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                const Flexible(
                  flex: 3,
                  child: Text(
                    'Capability set',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                Flexible(
                  flex: 2,
                  child: Text(
                    setName(sets, agent.setId),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: small(ws.textFaint),
                  ),
                ),
              ],
            ),
          ),
          Text('Change', style: small(ws.accent)),
        ],
      ),
    );
  }
}
