import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../entry_switch.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/capability_sets.dart';
import '../rust/api/thread_tools.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'area_state.dart';
import 'catalog_changes.dart';
import 'server_tools.dart';
import 'sync_report.dart';
import 'tool_choice.dart';

const _modes = [
  (BridgeToolMode.all, 'All tools'),
  (BridgeToolMode.readOnly, 'Read only'),
  (BridgeToolMode.selected, 'Selected'),
];

class ServerRow extends StatefulWidget {
  const ServerRow({
    super.key,
    required this.caps,
    required this.set,
    required this.server,
    required this.indented,
  });

  final CapabilitiesState caps;
  final BridgeCapabilitySet set;
  final BridgeCapabilityEntry server;
  final bool indented;

  @override
  State<ServerRow> createState() => _ServerRowState();
}

class _ServerRowState extends State<ServerRow> {
  final _find = TextEditingController();
  final _switch = FocusNode();
  var _open = false;
  var _writes = 0;
  BridgeToolChoice? _wanted;

  ServerToolLists? get _lists => widget.caps.seams.tools;

  String get _name => serverName(widget.server.name);

  BridgeToolChoice? get _held => widget.caps.tree.value
      ?.setOf(widget.set.id)
      ?.tools
      .where((choice) => choice.server == widget.server.id)
      .firstOrNull;

  ServerChoice get _choice {
    final seen = _lists?.of(_name);
    return ServerChoice(
      widget.server.id,
      _wanted ?? _held,
      seen == null || seen.signsIn ? null : seen.tools,
    );
  }

  @override
  void dispose() {
    _find.dispose();
    _switch.dispose();
    super.dispose();
  }

  void _show(bool open) => setState(() => _open = open);

  Future<void> _choose(BridgeToolChoice choice) async {
    setState(() {
      _writes++;
      _wanted = choice;
    });
    await widget.caps.chooseTools(widget.set, choice);
    if (!mounted) return;
    setState(() {
      if (--_writes == 0) _wanted = null;
    });
  }

  @override
  Widget build(BuildContext context) {
    final (set, id) = (widget.set, widget.server.id);
    final on = set.holds(id);
    void flip(bool on) => unawaited(widget.caps.switchInSet(set, id, on));
    if (!on) {
      return EntrySwitch(
        icon: LucideIcons.plug,
        name: _name,
        label: '$_name in ${set.name}',
        on: false,
        focusNode: _switch,
        indented: widget.indented,
        onChanged: flip,
      );
    }
    final choice = _choice;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(child: _opener(context, choice)),
            EntrySwitch(
              markOnly: true,
              name: _name,
              label: '$_name in ${set.name}',
              on: true,
              focusNode: _switch,
              onChanged: flip,
            ),
          ],
        ),
        if (_open)
          Padding(
            padding: EdgeInsetsDirectional.only(
              start: widget.indented ? WsMetrics.space5 : 0,
              top: WsMetrics.space1,
              bottom: WsMetrics.space2,
            ),
            child: _box(context, choice),
          ),
      ],
    );
  }

  Widget _opener(BuildContext context, ServerChoice choice) {
    final ws = context.ws;
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.arrowRight): () => _show(true),
        const SingleActivator(LogicalKeyboardKey.arrowLeft): () => _show(false),
      },
      child: ChromeButton(
        label: 'Tools of $_name in ${widget.set.name}, ${choice.note}',
        expanded: _open,
        onPressed: () => _show(!_open),
        builder: (context, _, focused) => FocusRing(
          shown: focused,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(WsMetrics.radius),
          ),
          child: EntryLine(
            icon: LucideIcons.plug,
            name: _name,
            indented: widget.indented,
            title: Row(
              spacing: WsMetrics.space1,
              children: [
                Flexible(child: Text(_name, style: uiStyle(ws.text))),
                Icon(
                  _open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                  size: 14,
                  color: ws.textFaint,
                ),
              ],
            ),
            trailing: Padding(
              padding: const EdgeInsetsDirectional.only(end: 10),
              child: Text(choice.note, style: smallStyle(ws.textFaint)),
            ),
          ),
        ),
      ),
    );
  }

  Widget _box(BuildContext context, ServerChoice choice) {
    final ws = context.ws;
    final signsIn = _lists?.of(_name)?.signsIn ?? false;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: 'Tools of $_name in ${widget.set.name}',
      child: Container(
        padding: const EdgeInsets.fromLTRB(
          WsMetrics.space3,
          10,
          WsMetrics.space3,
          WsMetrics.space2,
        ),
        decoration: roundedBox(null, border: ws.border),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (!signsIn || choice.mode != BridgeToolMode.all)
              Wrap(
                spacing: WsMetrics.space3,
                runSpacing: WsMetrics.space2,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  _segments(choice, signsIn: signsIn),
                  if (choice.known != null) ...[
                    _Find(controller: _find),
                    if (_lists?.host case final host?)
                      LiquidIconButton(
                        icon: LucideIcons.refreshCw,
                        tooltip: 'Look up again on $host',
                        spinning: _lists!.looksUp(_name),
                        onPressed: () => unawaited(_lists!.lookUp(_name)),
                      ),
                  ],
                ],
              ),
            if (choice.known case final known?)
              ValueListenableBuilder(
                valueListenable: _find,
                builder: (context, typed, _) => Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: _groups(choice, known, typed.text),
                ),
              )
            else
              ..._unknown(ws, choice, signsIn: signsIn),
            if (_lists?.problemOf(_name) case final problem?)
              Padding(
                padding: const EdgeInsets.only(top: WsMetrics.space2),
                child: Text(problem, style: captionStyle(ws.danger)),
              ),
            if (choice.known != null)
              Padding(
                padding: const EdgeInsets.only(top: WsMetrics.space2),
                child: Text(
                  'Off: the agent doesn’t see the tool, and a call is '
                  'refused. An agent with a terminal can still reach the '
                  'same service another way; only a read-only sign-in '
                  'prevents that.',
                  style: captionStyle(ws.textFaint),
                ),
              ),
          ],
        ),
      ),
    );
  }

  Widget _segments(ServerChoice choice, {required bool signsIn}) => Semantics(
    container: true,
    explicitChildNodes: true,
    label: 'Which tools',
    child: Segments<BridgeToolMode>(
      wrap: true,
      options: [
        for (final option in _modes)
          if (option.$1 == BridgeToolMode.all ||
              option.$1 == choice.mode ||
              !signsIn &&
                  (choice.known != null ||
                      option.$1 == BridgeToolMode.readOnly))
            option,
      ],
      selected: choice.mode,
      onSelect: (mode) {
        if (mode != choice.mode) unawaited(_choose(choice.withMode(mode)));
      },
    ),
  );

  List<Widget> _unknown(
    WsPalette ws,
    ServerChoice choice, {
    required bool signsIn,
  }) {
    final (lists, host) = (_lists, _lists?.host);
    final looks = lists?.looksUp(_name) ?? false;
    return [
      if (choice.mode != BridgeToolMode.all || !signsIn)
        const SizedBox(height: WsMetrics.space2),
      Text(
        signsIn
            ? '$_name asks for a sign-in, so a set can only give all of its '
                  'tools.'
            : 'Liquid doesn’t know this server’s tools yet.',
        style: uiStyle(ws.text),
      ),
      const SizedBox(height: 2),
      Text(
        [
          if (signsIn) ...[
            if (choice.mode != BridgeToolMode.all)
              'Until you choose All tools, threads with ${widget.set.name} '
                  'don’t get it.',
            'With a token as a header, single tools can be chosen.',
          ] else
            'An agent host starts it once to ask. It runs no tool.',
          if (host == null) 'No agent host is connected.',
        ].join(' '),
        style: captionStyle(ws.textFaint),
      ),
      if (host != null)
        Padding(
          padding: const EdgeInsets.only(top: WsMetrics.space2),
          child: Container(
            alignment: AlignmentDirectional.centerStart,
            transform: Matrix4.translationValues(-buttonPadding, 0, 0),
            child: SecondaryButton(
              label: looks
                  ? 'Looking up…'
                  : '${signsIn ? 'Look up again' : 'Look up'} on $host',
              disabledReason: 'The agent host is asking the server',
              onPressed: looks ? null : () => unawaited(lists!.lookUp(_name)),
            ),
          ),
        ),
    ];
  }

  List<Widget> _groups(
    ServerChoice choice,
    List<BridgeServerTool> known,
    String typed,
  ) {
    final wanted = typed.trim().toLowerCase();
    final shown = [
      for (final tool in known)
        if ('${tool.name}\n${tool.description}'.toLowerCase().contains(wanted))
          tool,
    ];
    final fresh = shown.where(choice.isNew).toList();
    final rest = shown.where((tool) => !choice.isNew(tool));
    return [
      if (shown.isEmpty)
        _GroupHeading(known.isEmpty ? 'No tools' : 'No tool matches'),
      for (final (title, note, tools) in [
        ('New since you chose', null, fresh),
        (
          'Only read',
          'as the server says',
          rest.where((tool) => tool.reads).toList(),
        ),
        (
          'Can change something',
          null,
          rest.where((tool) => !tool.reads).toList(),
        ),
      ])
        if (tools.isNotEmpty) ...[
          _GroupHeading(title, note: note),
          for (final tool in tools)
            _ToolRow(
              key: ValueKey(tool.name),
              tool: tool,
              set: widget.set.name,
              on: choice.on(tool),
              fresh: choice.isNew(tool),
              onChanged: (on) =>
                  unawaited(_choose(_choice.withTool(tool.name, on))),
            ),
        ],
    ];
  }
}

class _ToolRow extends StatelessWidget {
  const _ToolRow({
    super.key,
    required this.tool,
    required this.set,
    required this.on,
    required this.fresh,
    required this.onChanged,
  });

  final BridgeServerTool tool;
  final String set;
  final bool on;
  final bool fresh;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) => EntrySwitch(
    name: tool.name,
    label: '${tool.name} in $set',
    note: fresh ? 'New' : null,
    on: on,
    onChanged: onChanged,
    title: LayoutBuilder(
      builder: (context, room) => Row(
        spacing: WsMetrics.space3,
        children: [
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: room.maxWidth * 0.7),
            child: Text(
              tool.name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: monoStyle(context),
            ),
          ),
          Expanded(
            child: Text(
              tool.description,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: captionStyle(context.ws.textFaint),
            ),
          ),
        ],
      ),
    ),
  );
}

class _GroupHeading extends StatelessWidget {
  const _GroupHeading(this.text, {this.note});

  final String text;
  final String? note;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Padding(
      padding: const EdgeInsets.only(
        top: WsMetrics.space2,
        bottom: WsMetrics.space1,
      ),
      child: Wrap(
        spacing: WsMetrics.space2,
        children: [
          Semantics(
            header: true,
            child: Text(
              text,
              style: captionStyle(ws.textMuted, weight: WsMetrics.fwSemibold),
            ),
          ),
          if (note case final note?)
            Text(note, style: captionStyle(ws.textFaint)),
        ],
      ),
    );
  }
}

class _Find extends StatelessWidget {
  const _Find({required this.controller});

  final TextEditingController controller;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      width: 200,
      height: 28,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
      alignment: Alignment.centerLeft,
      decoration: roundedBox(null, border: ws.borderStrong),
      child: Row(
        spacing: WsMetrics.space2,
        children: [
          Icon(LucideIcons.search, size: 14, color: ws.textFaint),
          Expanded(
            child: TextField(
              key: const Key('find a tool'),
              controller: controller,
              style: compactStyle(ws.text),
              decoration: InputDecoration.collapsed(
                hintText: 'Find a tool',
                hintStyle: TextStyle(color: ws.textFaint),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
