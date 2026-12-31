import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../controls.dart';
import '../../menu.dart';
import '../../theme/glass.dart';
import '../../theme/icons.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import '../page_block.dart';
import '../paste.dart' show writeClipboard;
import '../section/section_links.dart';
import '../workspace_state.dart';
import 'web_embeds.dart';
import 'web_engine.dart';

const webEmbedHeight = 480.0;

String shownHost(String host) =>
    host.length > 40 ? '…${host.substring(host.length - 39)}' : host;

class const WebEmbedBlock({
  super.key,
  required super.views,
  required super.view,
  required final bool loads,
}) extends PageBlock {
  @override
  State<WebEmbedBlock> createState() => _WebEmbedBlockState();
}

class _WebEmbedBlockState() extends State<WebEmbedBlock> {
  late final _state = widget.views.state;
  late final BlockWatch _watch;
  WebEmbed? _embed;

  @override
  void initState() {
    super.initState();
    _watch = BlockWatch(
      widget.views,
      widget.view.block,
      _read,
      _state.readFailed,
    );
  }

  @override
  void dispose() {
    _watch.dispose();
    super.dispose();
  }

  Future<void> _read() async {
    final (page, block) = (widget.views.page, widget.view.block);
    try {
      final answer = await _state.read(query(.embed, page: page, block: block));
      final read = answer.embed;
      if (!mounted || read == null) return;
      final embed = widget.loads
          ? _state.webEmbeds.onPage(page, widget.view, read, answer.enteredHere)
          : WebEmbed(page, block, null, read.name, Uri.parse(read.address));
      setState(() => _embed = embed);
    } on Object catch (error) {
      if (mounted) _state.readFailed(error);
    }
  }

  Future<void> _edit(WebEmbed embed) async {
    final link = await pickLink(
      context,
      title: embed.name,
      url: '${embed.address}',
      embed: true,
    );
    if (link == null || !mounted) return;
    await widget.views.write(
      mutation(
        .setEmbed,
        page: widget.views.page,
        block: widget.view.block,
        embed: embedOf(link),
      ),
      [widget.view.block],
    );
  }

  @override
  Widget build(BuildContext context) => switch (_embed) {
    null => const SizedBox(height: WsMetrics.rowHeader),
    final embed => WebEmbedView(
      embeds: _state.webEmbeds,
      embed: embed,
      loads: widget.loads,
      onEdit: widget.loads ? () => _state.track(_edit(embed)) : null,
    ),
  };
}

class const WebEmbedView({
  super.key,
  required final WebEmbeds embeds,
  required final WebEmbed embed,
  final bool full = false,
  final bool loads = true,
  final VoidCallback? onEdit,
}) extends StatelessWidget {
  void _browse([String? url]) =>
      unawaited(Links.browse(url ?? '${embed.shown}'));

  void _tell(String method) =>
      unawaited(WebEngine.call(method, {'id': embed.id}));

  void _fill(bool full) => embeds.fill(embed, full: full);

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent || !node.hasPrimaryFocus) return .ignored;
    switch (event.logicalKey) {
      case .enter:
        _tell('focus');
      case .escape when full:
        _fill(false);
      default:
        return .ignored;
    }
    return .handled;
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([embed, embeds.full, embed.focus]),
    builder: (context, _) {
      final ws = context.ws;
      final running = embed.id != null;
      return Semantics(
        container: true,
        label: '${embed.name}, web page',
        child: Container(
          margin: full ? null : const .symmetric(vertical: WsMetrics.space1),
          clipBehavior: .antiAlias,
          decoration: roundedBox(
            ws.card,
            border: embed.focus.hasPrimaryFocus ? ws.accent : ws.border,
          ),
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: [
              _bar(ws, running),
              if (embed.note != null || embed.kept && !running)
                _line(ws, running),
              if (running)
                if (full) Expanded(child: _page()) else _inline(),
            ],
          ),
        ),
      );
    },
  );

  Widget _bar(WsPalette ws, bool running) => Container(
    height: WsMetrics.rowHeader,
    padding: const .symmetric(horizontal: WsMetrics.space2),
    decoration: ruledBox(ws),
    child: Row(
      children: [
        if (running && embed.back)
          LiquidIconButton(
            icon: LucideIcons.arrowLeft,
            tooltip: 'Back',
            onPressed: () => _tell('back'),
          )
        else
          Padding(
            padding: const .all(WsMetrics.space2),
            child: SmallIcon(LucideIcons.globe, ws.textMuted),
          ),
        Expanded(
          child: Row(
            children: [
              Flexible(
                flex: 2,
                child: OneLine(
                  embed.name,
                  compactStyle(ws.text, WsMetrics.fwSemibold),
                ),
              ),
              const SizedBox(width: WsMetrics.space2),
              Flexible(
                flex: 3,
                child: SingleChildScrollView(
                  scrollDirection: .horizontal,
                  reverse: true,
                  child: Text(
                    '${shownHost(embed.shown.host)}'
                    '${embed.kept ? '' : ' · only for you'}',
                    style: compactStyle(ws.textMuted),
                  ),
                ),
              ),
            ],
          ),
        ),
        if (running && !full)
          LiquidIconButton(
            icon: LucideIcons.maximize2,
            tooltip: 'Full screen',
            onPressed: () => _fill(true),
          ),
        LiquidIconButton(
          icon: LucideIcons.externalLink,
          tooltip: 'Open in browser',
          onPressed: _browse,
        ),
        if (!full && (running || !embed.kept || embed.asks != null))
          LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Close the web page',
            onPressed: () => unawaited(embeds.close(embed)),
          ),
        MenuButton<VoidCallback>(
          icon: LucideIcons.ellipsis,
          tooltip: 'More actions',
          end: true,
          onSelected: (act) => act(),
          entries: (choose) => [
            if (running)
              MenuRow(
                label: 'Reload',
                onTap: () => choose(() => _tell('reload')),
              ),
            MenuRow(
              label: 'Copy link',
              onTap: () => choose(() => writeClipboard('${embed.shown}')),
            ),
            if (onEdit case final edit?)
              MenuRow(label: 'Edit address…', onTap: () => choose(edit)),
            if (_loads) ...[
              const MenuDivider(),
              MenuRow(
                label: 'Clear cookies',
                onTap: () =>
                    choose(() => unawaited(embeds.clearCookies(embed))),
              ),
            ],
          ],
        ),
        if (full)
          SecondaryButton(
            label: 'Done',
            icon: LucideIcons.minimize2,
            onPressed: () => _fill(false),
          ),
      ],
    ),
  );

  bool get _loads => loads && WebEngine.here;

  String? get _said => switch (embed.asks) {
    final asks? =>
      'This address is in the network you are in now. Load it only if you '
          'know the device.'
          '${asks.isScheme('http') ? ' The connection is not encrypted.' : ''}',
    null when embed.note == null && _loads =>
      '${shownHost(embed.shown.host)} then sees your internet address.',
    null => embed.note,
  };

  Widget _line(WsPalette ws, bool running) => Padding(
    padding: const .symmetric(
      horizontal: WsMetrics.space3,
      vertical: WsMetrics.space2,
    ),
    child: Row(
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: .start,
            children: [
              if (embed.kept && !running) AddressText('${embed.shown}'),
              if (_said case final said?)
                Semantics(
                  liveRegion: true,
                  child: Text(said, style: compactStyle(ws.textMuted)),
                ),
            ],
          ),
        ),
        if (!running && !embed.refused && _loads)
          SecondaryButton(
            label: 'Load',
            focusable: true,
            onPressed: () => unawaited(embeds.load(embed)),
          )
        else if (embed.elsewhere ?? (running ? null : '${embed.address}')
            case final url?)
          SecondaryButton(
            label: 'Open in browser',
            focusable: true,
            onPressed: () => _browse(url),
          ),
      ],
    ),
  );

  Widget _inline() => SizedBox(
    height: webEmbedHeight,
    child: embeds.full.value == embed ? null : _page(),
  );

  Widget _page() => Focus(
    focusNode: embed.focus,
    onKeyEvent: _key,
    child: embed.open
        ? _Shown(WebEngine.view(embed.id!))
        : const SizedBox.expand(),
  );
}

class const _Shown(final Widget page) extends StatefulWidget {
  @override
  State<_Shown> createState() => _ShownState();
}

class _ShownState() extends State<_Shown> {
  void _count(int by) => WidgetsBinding.instance.addPostFrameCallback(
    (_) => webPagesShown.value += by,
  );

  @override
  void initState() {
    super.initState();
    _count(1);
  }

  @override
  void dispose() {
    _count(-1);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.page;
}
