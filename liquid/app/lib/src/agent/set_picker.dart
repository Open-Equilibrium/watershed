import 'dart:async';

import 'package:flutter/material.dart';

import '../menu.dart';
import '../rust/api/thread_tools.dart';
import '../session/agents_state.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'adjust_tools.dart';
import 'end_work.dart';
import 'session_card_layout.dart';
import 'session_card_rows.dart';
import 'permissions_menu.dart' show StartChip;
import 'set_rules.dart';

const customTools = 'This thread has its own tools and follows no set.';

const _applies = 'Applies from the next message.';
const _menuWidth = 368.0;

String changesText(int changes) =>
    changes == 1 ? '1 change' : '$changes changes';

List<MenuEntry> _setEntries({
  required BridgeHostSets sets,
  required bool Function(String? id) current,
  required String caption,
  required void Function(String? id)? onPick,
  HostAgent? agent,
}) {
  MenuRow row(String? id, String name, {IconData? icon, String detail = ''}) {
    final checked = current(id);
    return .custom(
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

class const _Glyph(final IconData? icon) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: WsMetrics.iconMd,
    child: icon == null
        ? null
        : Icon(icon, size: WsMetrics.iconMd, color: context.ws.textMuted),
  );
}

class const _SetLabel({
  required final String name,
  required final String detail,
  required final bool checked,
  required final bool wideDetail,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final title = Text(
      name,
      maxLines: 1,
      overflow: .ellipsis,
      style: uiStyle(ws.text),
    );
    final note = Text(
      detail,
      maxLines: 1,
      overflow: .ellipsis,
      textAlign: .end,
      style: smallStyle(ws.textFaint),
    );
    return Semantics(
      label: detail.isEmpty ? name : '$name, $detail',
      checked: checked,
      inMutuallyExclusiveGroup: true,
      child: ExcludeSemantics(
        child: Padding(
          padding: .only(right: checked ? 0 : menuInset + WsMetrics.iconMd),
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

class const _Caption(final String text) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .fromLTRB(
      menuInset,
      WsMetrics.space1,
      menuInset,
      WsMetrics.space2,
    ),
    child: Text(
      text,
      style: captionStyle(context.ws.textFaint, line: WsMetrics.lhSmallDense),
    ),
  );
}

class const SetPicker({
  super.key,
  required final SessionState state,
  required final ThreadSession thread,
  required final bool iconOnly,
  required final double maxWidth,
}) extends StatefulWidget {
  @override
  State<SetPicker> createState() => _SetPickerState();
}

class _SetPickerState() extends State<SetPicker> {
  final _tip = GlobalKey<TooltipState>();
  late final _changes = Listenable.merge([
    widget.thread.tools,
    widget.thread.status,
    widget.thread.starting,
    widget.thread.queued,
    widget.thread.turns,
    widget.thread.activity,
    widget.thread.model,
    widget.thread.providers,
    widget.state.agents.composing,
    widget.state.agents.list,
  ]);

  ThreadTools get _tools => widget.thread.tools;

  bool get _endable => _tools.reachesLost || _tools.held;

  void _explain() => _tip.currentState?.ensureTooltipVisible();

  List<MenuEntry> _entries(ValueChanged<VoidCallback> choose) {
    final (sets, shown) = (_tools.sets, _tools.shown);
    if (sets == null || shown == null) return const [];
    final custom = shown.kind == .custom;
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
          sets,
        ),
        if (custom) customTools,
        if (shown.pending)
          'A change to ${setName(sets, shown.setId)} waits until the current '
              'work finishes.',
        _tools.held
            ? setHeld
            : _tools.closed
            ? setClosed
            : _applies,
      ].join('\n'),
    );
    if (_tools.adjustable) {
      entries.insertAll(entries.length - 1, [
        MenuRow(
          icon: LucideIcons.slidersHorizontal,
          label: 'Adjust for this thread…',
          onTap: _tools.closed
              ? null
              : () => choose(() => showAdjustTools(context, widget.thread)),
        ),
        const MenuDivider(),
      ]);
    }
    if (_endable) {
      final thread = widget.thread;
      entries.addAll([
        const MenuDivider(),
        MenuRow(
          key: const Key('end work'),
          icon: LucideIcons.square,
          label: '${endingLabel(1, thread.queuedMessages)}…',
          danger: true,
          onTap: () =>
              choose(() => showEndWork(context, widget.state, [thread.place])),
        ),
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
      final custom = shown.kind == .custom;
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
          enabled: !closed || _endable,
          label: label,
          child: Tooltip(
            key: _tip,
            message: _tools.held
                ? setHeld
                : closed
                ? setClosed
                : label,
            excludeFromSemantics: !closed,
            child: InkWell(
              borderRadius: .circular(WsMetrics.radiusRound),
              focusColor: context.ws.glassHighlightRim,
              onFocusChange: (focused) {
                if (closed && focused) _explain();
                if (!focused) Tooltip.dismissAllToolTips();
              },
              onTap: closed && !_endable ? _explain : open,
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
                              style: compactStyle(context.ws.textFaint),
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

class const AgentSetRow({
  super.key,
  required final SessionState state,
  required final HostAgent hosted,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final thread = state.thread;
    final sets = thread.tools.sets;
    if (sets == null) return const SizedBox.shrink();
    final agent = hosted.agent;
    TextStyle small(Color color) => smallStyle(color);
    return MenuButton<String?>(
      end: true,
      fromChecked: true,
      width: _menuWidth,
      group: cardTapGroup,
      listenable: .merge([
        thread.tools,
        thread.status,
        thread.turns,
        thread.activity,
      ]),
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
        final offered = thread.tools.sets ?? sets;
        final current = setNamed(offered, agent.setId)?.id;
        return _setEntries(
          sets: offered,
          current: (id) => id == current,
          onPick: closed ? null : choose,
          caption: [
            ?providerNote(
              thread.providers.value,
              agent.model.instance,
              offered,
            ),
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
              mainAxisAlignment: .spaceBetween,
              children: [
                const Flexible(
                  flex: 3,
                  child: Text(
                    'Capability set',
                    maxLines: 1,
                    overflow: .ellipsis,
                  ),
                ),
                Flexible(
                  flex: 2,
                  child: Text(
                    setName(sets, agent.setId),
                    maxLines: 1,
                    overflow: .ellipsis,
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
