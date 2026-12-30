import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../controls.dart';
import '../../menu.dart';
import '../../theme/glass.dart';
import '../../theme/icons.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import '../paste.dart' show writeClipboard;
import '../section/section_links.dart';
import 'web_embeds.dart';
import 'web_engine.dart';

const webEmbedHeight = 480.0;

String shownHost(String host) =>
    host.length > 40 ? '…${host.substring(host.length - 39)}' : host;

class const WebEmbedView({
  super.key,
  required final WebEmbeds embeds,
  required final WebEmbed embed,
  final bool full = false,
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
      final note = embed.note;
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
              if (note != null) _note(ws, note, running),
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
                child: OneLine(
                  embed.name,
                  compactStyle(ws.text, WsMetrics.fwSemibold),
                ),
              ),
              const SizedBox(width: WsMetrics.space2),
              Flexible(
                flex: 4,
                child: SingleChildScrollView(
                  scrollDirection: .horizontal,
                  reverse: true,
                  child: Text(
                    '${shownHost(embed.shown.host)} · only for you',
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
        if (!full)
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
            const MenuDivider(),
            MenuRow(
              label: 'Clear cookies',
              onTap: () => choose(() => unawaited(embeds.clearCookies(embed))),
            ),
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

  Widget _note(WsPalette ws, String note, bool running) => Padding(
    padding: const .symmetric(
      horizontal: WsMetrics.space3,
      vertical: WsMetrics.space2,
    ),
    child: Row(
      children: [
        Expanded(
          child: Semantics(
            liveRegion: true,
            child: Text(note, style: compactStyle(ws.textMuted)),
          ),
        ),
        if (!running && !embed.refused)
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
