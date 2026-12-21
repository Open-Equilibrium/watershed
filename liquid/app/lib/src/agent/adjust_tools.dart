import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart' show menuInset;
import '../rust/api/thread_tools.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'set_picker.dart';

const _liquidSkills = ['liquid-workspace', 'liquid-tables', 'liquid-apps'];

void showAdjustTools(
  BuildContext context,
  SessionState state,
  ThreadSession thread,
) => unawaited(
  showDialog<void>(
    context: context,
    builder: (_) => _AdjustTools(state: state, thread: thread),
  ),
);

class _AdjustTools extends StatefulWidget {
  const _AdjustTools({required this.state, required this.thread});

  final SessionState state;
  final ThreadSession thread;

  @override
  State<_AdjustTools> createState() => _AdjustToolsState();
}

class _AdjustToolsState extends State<_AdjustTools> {
  final _reset = FocusNode(debugLabel: 'Reset');
  final _done = FocusNode(debugLabel: 'Done');

  ThreadTools get _tools => widget.thread.tools;

  @override
  void initState() {
    super.initState();
    widget.state.current.addListener(_close);
  }

  @override
  void dispose() {
    widget.state.current.removeListener(_close);
    _reset.dispose();
    _done.dispose();
    super.dispose();
  }

  void _close() {
    final route = ModalRoute.of(context);
    if (route == null || !route.isActive) return;
    Navigator.of(context).removeRoute(route);
  }

  KeyEventResult _enter(FocusNode _, KeyEvent event) {
    if (event is! KeyDownEvent ||
        event.logicalKey != LogicalKeyboardKey.enter ||
        _reset.hasFocus) {
      return KeyEventResult.ignored;
    }
    _close();
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => Focus(
    autofocus: true,
    onKeyEvent: _enter,
    child: Dialog(
      key: const Key('adjust tools'),
      backgroundColor: Colors.transparent,
      elevation: 0,
      child: FloatingPanel(
        constraints: const BoxConstraints(maxWidth: 560),
        child: Material(
          type: MaterialType.transparency,
          child: ListenableBuilder(
            listenable: Listenable.merge([
              _tools,
              widget.thread.status,
              widget.thread.starting,
            ]),
            builder: (context, _) {
              final (sets, shown) = (_tools.sets, _tools.shown);
              return sets == null || shown == null
                  ? const SizedBox.shrink()
                  : _content(context, sets, shown);
            },
          ),
        ),
      ),
    ),
  );

  Widget _content(
    BuildContext context,
    BridgeHostSets sets,
    BridgeThreadTools shown,
  ) {
    final ws = context.ws;
    final faint = TextStyle(
      fontSize: WsMetrics.fsSmall,
      height: WsMetrics.lhSmallDense / WsMetrics.fsSmall,
      color: ws.textFaint,
    );
    final set = setNamed(sets, shown.setId);
    final base = setName(sets, shown.setId);
    final BridgeToolChanges(:skills, :servers) = shown.changes;
    final instructions = [
      for (final source in _tools.instructions)
        if (source.origin == BridgeInstructionOrigin.everyAgent) source.name,
    ];
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(
            WsMetrics.space6,
            WsMetrics.space4,
            menuInset,
            WsMetrics.space3,
          ),
          child: Row(
            children: [
              Expanded(
                child: Text(
                  'Adjust for this thread',
                  style: Theme.of(context).textTheme.titleSmall
                      ?.copyWith(fontWeight: WsMetrics.fwSemibold),
                ),
              ),
              LiquidIconButton(
                icon: LucideIcons.x,
                tooltip: 'Close',
                onPressed: _close,
              ),
            ],
          ),
        ),
        Flexible(
          child: SingleChildScrollView(
            padding: const EdgeInsets.symmetric(horizontal: _inset),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _Line(
                  height: WsMetrics.sizeButton,
                  end: 0,
                  children: [
                    Expanded(
                      child: Text.rich(
                        TextSpan(
                          text: 'Starts from ',
                          children: [
                            TextSpan(
                              text: base,
                              style: TextStyle(
                                color: ws.text,
                                fontWeight: WsMetrics.fwSemibold,
                              ),
                            ),
                            const TextSpan(text: '. Changes only this thread.'),
                          ],
                        ),
                        style: faint,
                      ),
                    ),
                    if (!_tools.closed &&
                        (skills.isNotEmpty || servers.isNotEmpty))
                      SecondaryButton(
                        label: 'Reset to $base',
                        color: ws.accent,
                        focusNode: _reset,
                        onPressed: () => unawaited(_tools.reset()),
                      ),
                  ],
                ),
                if (instructions.isNotEmpty) ...[
                  const _Heading('Instructions'),
                  for (final name in instructions)
                    _Line(
                      children: [
                        _Name(LucideIcons.fileText, name),
                        Text('Every agent', style: faint),
                      ],
                    ),
                ],
                const _Heading('Skills'),
                _Line(
                  children: [
                    _Name(LucideIcons.bookText, _liquidSkills.join(', ')),
                    Text('Always on', style: faint),
                  ],
                ),
                for (final name in _names(sets.skills, set?.skills, skills))
                  if (!_liquidSkills.contains(name))
                    _switch(name, set?.skills, skills, server: false),
                const _Heading('MCP servers'),
                for (final name in _names(sets.servers, set?.servers, servers))
                  _switch(name, set?.servers, servers, server: true),
              ],
            ),
          ),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(
            WsMetrics.space6,
            WsMetrics.space4,
            WsMetrics.space5,
            WsMetrics.space5,
          ),
          child: Row(
            spacing: WsMetrics.space4,
            children: [
              Expanded(
                child: Text(
                  [
                    'Off: a server doesn’t start; a skill is hidden, its files '
                        'and CLIs stay readable.',
                    ?providerNote(
                      widget.thread.providers.value,
                      widget.thread.model.value?.instance,
                    ),
                    _tools.closed
                        ? setClosed
                        : 'Applies from the thread’s next message.',
                  ].join('\n'),
                  style: faint,
                ),
              ),
              PrimaryButton(label: 'Done', focusNode: _done, onPressed: _close),
            ],
          ),
        ),
      ],
    );
  }

  List<String> _names(
    List<BridgeSetEntry> offered,
    List<String>? named,
    List<BridgeToolSwitch> changes,
  ) => {
    for (final entry in offered) entry.name,
    ...?named,
    for (final change in changes) change.name,
  }.toList()..sort((a, b) => a.toLowerCase().compareTo(b.toLowerCase()));

  Widget _switch(
    String name,
    List<String>? named,
    List<BridgeToolSwitch> changes, {
    required bool server,
  }) {
    final own = changes.where((change) => change.name == name).firstOrNull;
    final on = own?.enabled ?? named?.contains(name) ?? false;
    return Builder(
      builder: (context) => _Line(
        children: [
          _Name(server ? LucideIcons.plug : LucideIcons.bookText, name),
          if (own != null)
            Text(
              on ? 'On here' : 'Off here',
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: context.ws.textFaint,
              ),
            ),
          SizedBox(
            width: 36,
            height: 24,
            child: FittedBox(
              child: Semantics(
                label: '$name in this thread',
                child: Switch(
                  key: Key('switch $name'),
                  value: on,
                  onChanged: _tools.closed
                      ? null
                      : (on) => unawaited(
                          _tools.turn(name, server: server, on: on),
                        ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

const _inset = WsMetrics.space4;

class _Heading extends StatelessWidget {
  const _Heading(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      menuInset,
      WsMetrics.space3,
      menuInset,
      0,
    ),
    child: Semantics(
      header: true,
      child: Text(
        text,
        style: TextStyle(
          fontSize: WsMetrics.fsSmall,
          height: WsMetrics.lhSmallDense / WsMetrics.fsSmall,
          fontWeight: WsMetrics.fwSemibold,
          color: context.ws.textMuted,
        ),
      ),
    ),
  );
}

class _Line extends StatelessWidget {
  const _Line({
    required this.children,
    this.height = WsMetrics.rowMenu,
    this.end = menuInset,
  });

  final List<Widget> children;
  final double end;
  final double height;

  @override
  Widget build(BuildContext context) => SizedBox(
    height: height,
    child: Padding(
      padding: EdgeInsets.only(left: menuInset, right: end),
      child: Row(spacing: menuInset, children: children),
    ),
  );
}

class _Name extends StatelessWidget {
  const _Name(this.icon, this.name);

  final IconData icon;
  final String name;

  @override
  Widget build(BuildContext context) => Expanded(
    child: Row(
      spacing: menuInset,
      children: [
        Icon(icon, size: WsMetrics.iconMd, color: context.ws.textMuted),
        Flexible(
          child: Text(
            name,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(fontSize: WsMetrics.fsUi, color: context.ws.text),
          ),
        ),
      ],
    ),
  );
}
