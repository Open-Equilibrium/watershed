import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/capabilities_area.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/page_view.dart';
import '../workspace/workspace_state.dart';
import 'area_header.dart';
import 'area_meta.dart';
import 'area_page.dart';
import 'area_state.dart';
import 'cli_page.dart';
import 'how_used.dart';
import 'set_page.dart';
import 'sets_popover.dart';
import '../agent/key_pastes.dart';

const _propertyName = 88.0;
const _settle = Duration(milliseconds: 600);

class CapabilitiesContent extends StatelessWidget {
  const CapabilitiesContent({
    super.key,
    required this.caps,
    this.agents = const [],
  });

  final CapabilitiesState caps;
  final List<HostAgent> agents;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      caps.tree,
      caps.selected,
      caps.notes,
      caps.seams.changes,
    ]),
    builder: (context, _) {
      if (caps.seams.firstOpen() case final screen?) return screen;
      final tree = caps.tree.value;
      if (tree == null) return const SizedBox.shrink();
      final open = caps.selected.value;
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
      if (item == null) return const SizedBox.shrink();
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
        header: AreaHeader.item(context, caps, item),
        meta: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _TitleRefusal(caps: caps, item: item),
            AreaMeta(caps: caps, item: item, agents: agents),
            if (item.kind != BridgeCapabilityKind.skillPage)
              SetsBar(caps: caps, item: item),
            ?caps.seams.githubNotice(item.id),
            if (item.kind == BridgeCapabilityKind.skill) ...[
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

class _TitleRefusal extends StatelessWidget {
  const _TitleRefusal({required this.caps, required this.item});

  final CapabilitiesState caps;
  final CapabilityItem item;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: caps.titleRefusal,
    builder: (context, refusal, _) {
      if (refusal == null || refusal.item != item.id) {
        return const SizedBox.shrink();
      }
      return Padding(
        padding: const EdgeInsets.only(top: WsMetrics.space2),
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

class _Description extends StatefulWidget {
  const _Description({super.key, required this.caps, required this.skill});

  final CapabilitiesState caps;
  final BridgeSkillEntry skill;

  @override
  State<_Description> createState() => _DescriptionState();
}

TextStyle _propertyStyle(WsPalette ws) => TextStyle(
  fontSize: WsMetrics.fsCompact,
  height: WsMetrics.lhCompact / WsMetrics.fsCompact,
  color: ws.textMuted,
);

class _DescriptionState extends State<_Description> {
  late final _text = TextEditingController(text: widget.skill.description);
  late String _saved = widget.skill.description;
  Timer? _timer;

  void _typed(String _) {
    _timer?.cancel();
    _timer = Timer(_settle, _save);
  }

  void _save() {
    _timer?.cancel();
    final text = _text.text.trim();
    if (text.isEmpty || text == _saved) return;
    _saved = text;
    unawaited(widget.caps.setDescription(widget.skill.id, text));
  }

  @override
  void dispose() {
    _save();
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = _propertyStyle(ws);
    return Padding(
      padding: const EdgeInsets.only(top: WsMetrics.space3),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space3,
        children: [
          SizedBox(
            width: _propertyName,
            child: Text('Description', style: style),
          ),
          Expanded(
            child: WithoutKeys(
              builder: (keys) => TextField(
                key: const Key('skill description'),
                controller: _text,
                maxLines: null,
                onChanged: _typed,
                onTapOutside: (_) => _save(),
                style: style.copyWith(color: ws.text),
                decoration: InputDecoration.collapsed(
                  hintText: 'What it does and when to use it',
                  hintStyle: TextStyle(color: ws.textFaint),
                ).copyWith(isDense: true),
                inputFormatters: [keys],
                contextMenuBuilder: keys.menu,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _Use extends StatelessWidget {
  const _Use({required this.caps, required this.skill});

  final CapabilitiesState caps;
  final BridgeSkillEntry skill;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: WsMetrics.space2),
    child: Row(
      spacing: WsMetrics.space3,
      children: [
        SizedBox(
          width: _propertyName,
          child: Text('How it’s used', style: _propertyStyle(context.ws)),
        ),
        Flexible(
          child: Segments<bool>(
            wrap: true,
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

class _CodeSurface extends StatelessWidget {
  const _CodeSurface({
    required this.caps,
    required this.item,
    required this.agents,
  });

  final CapabilitiesState caps;
  final CapabilityItem item;
  final List<HostAgent> agents;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final body = switch ((item.liquid, caps.seams.codeEditor)) {
      _ when item.hostOnly => const SizedBox.shrink(),
      (final _?, _) => SelectableText(
        item.text ?? '',
        style: codeStyle(context).copyWith(color: ws.text),
      ),
      (null, final editor?) => editor(item.id, item.fileName),
      (null, null) => _PlainCode(
        key: ValueKey('code ${item.id}'),
        caps: caps,
        code: item.id,
      ),
    };
    return AreaPage(
      header: AreaHeader.item(context, caps, item),
      title: item.title,
      muted: item.hostOnly,
      children: [
        AreaMeta(caps: caps, item: item, agents: agents),
        if (item.inSets ||
            (item.liquid != null && item.kind == BridgeCapabilityKind.skill))
          SetsBar(caps: caps, item: item)
        else
          const SizedBox(height: WsMetrics.space4),
        body,
      ],
    );
  }
}

class _PlainCode extends StatefulWidget {
  const _PlainCode({super.key, required this.caps, required this.code});

  final CapabilitiesState caps;
  final String code;

  @override
  State<_PlainCode> createState() => _PlainCodeState();
}

class _PlainCodeState extends State<_PlainCode> {
  TextEditingController? _text;
  String _saved = '';
  Timer? _timer;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    try {
      final text = await widget.caps.api.capabilitiesCodeText(
        code: widget.code,
      );
      if (!mounted) return;
      setState(() {
        _saved = text;
        _text = TextEditingController(text: text);
      });
    } on Object catch (error) {
      widget.caps.workspace.report('Liquid could not read this file: $error');
    }
  }

  void _typed(String _) {
    _timer?.cancel();
    _timer = Timer(_settle, _save);
  }

  void _save() {
    _timer?.cancel();
    final text = _text?.text;
    if (text == null || text == _saved) return;
    _saved = text;
    unawaited(
      widget.caps.workspace
          .track(
            widget.caps.api.capabilitiesSetCodeText(
              code: widget.code,
              text: text,
            ),
          )
          .then<void>(
            (_) {},
            onError: (Object error) => widget.caps.workspace.report(
              'Liquid did not save this file: $error',
            ),
          ),
    );
  }

  @override
  void dispose() {
    _save();
    _text?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final text = _text;
    if (text == null) return const SizedBox.shrink();
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space3),
      decoration: BoxDecoration(
        color: ws.subtle,
        borderRadius: BorderRadius.circular(WsMetrics.radius),
      ),
      child: TextField(
        key: const Key('capability code'),
        controller: text,
        maxLines: null,
        onChanged: _typed,
        style: codeStyle(context).copyWith(color: ws.text),
        decoration: const InputDecoration.collapsed(hintText: null),
      ),
    );
  }
}
