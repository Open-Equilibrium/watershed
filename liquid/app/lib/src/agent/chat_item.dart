import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../diff/revert_dialog.dart';
import '../links/thread_link.dart';
import '../rust/api/events.dart';
import '../rust/api/timeline.dart';
import '../session/assistant_citation.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/markdown_view.dart';
import '../workspace/section/section_links.dart';
import '../workspace/workspace_state.dart';
import 'app_embed.dart';
import 'work_rows.dart';
import 'citation_text.dart';
import 'event_rows.dart';
import 'folded_text.dart';
import 'host_picture.dart';
import 'image_viewer.dart';
import 'html_render.dart';
import 'html_render_webkit.dart';
import 'agent_chat.dart';
import 'media_tile.dart';
import 'message_actions.dart';
import 'plan_card.dart';
import 'row_message.dart';
import 'sent_files.dart';
import 'sent_text.dart';
import 'task_list_row.dart';

const _pictureBound = 480.0;

class ItemTile extends StatelessWidget {
  const ItemTile({
    super.key,
    required this.item,
    required this.state,
    this.workspace,
    this.openCode,
    this.replyPlace,
    this.continuesSteer = false,
  });

  final ItemView item;
  final SessionState state;
  final WorkspaceState? workspace;
  final ValueChanged<String>? openCode;
  final ({bool last, bool alwaysVisible})? replyPlace;
  final bool continuesSteer;

  static HtmlRenderView renderView = webKitHtmlRenderView;

  AssistantCitation? _citation(String selected, String source) {
    final thread = state.thread.session?.id;
    final environment = state.thread.key.environment;
    final message = item.messageId;
    if (thread == null || environment == null || message == null) return null;
    return citationOf(
      environmentId: environment,
      threadId: thread,
      messageId: message,
      source: source,
      selected: selected,
    );
  }

  String? get _promptLink {
    final environment = state.thread.key.environment;
    final message = item.messageId;
    return environment == null || message == null
        ? null
        : threadLinkOf((
            environment: environment,
            thread: state.thread.key.thread,
            message: message,
          ));
  }

  void _cited(String selected, ValueChanged<AssistantCitation> use) {
    final cite = _citation(selected, chatMarkdownPlainText(item.text.value));
    if (cite == null) {
      state.notify(NoticeLevel.info, 'That selection cannot be cited.');
      return;
    }
    use(cite);
  }

  void _cite(String selected) => _cited(selected, state.addCitation);

  ValueChanged<String>? _askAside() {
    final thread = state.thread;
    if (thread.sideChatRefusal != null) return null;
    return (selected) => _cited(
      selected,
      (cite) => unawaited(
        thread.startSideChat(draft: '${assistantCitationLink(cite)} '),
      ),
    );
  }

  void _reply() {
    final source = chatMarkdownPlainText(item.text.value);
    final cite = _citation(quotedStart(source), source);
    if (cite == null) {
      state.notify(NoticeLevel.info, 'That response cannot be replied to.');
      return;
    }
    state.composerDrafts.replyTo(cite);
  }

  Widget _sentText(String text, TextStyle? prose) {
    if (rowOrderIn(text) case final order?) {
      return RowMessage(order, workspace: workspace, style: prose);
    }
    final split = splitAssistantCitations(text);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: WsMetrics.space2,
      children: [
        for (final cite in split.citations)
          CitationChip(
            cite,
            onOpen: () => unawaited(
              state.openSource(cite.threadId, environment: cite.environmentId),
            ),
          ),
        if (split.body.isNotEmpty)
          SentText(
            split.body,
            style: prose,
            openPage: _openPage,
            openCode: openCode,
            openSource: _openSource,
          ),
      ],
    );
  }

  void Function(String page)? get _openPage {
    final workspace = this.workspace;
    if (workspace == null) return null;
    return (page) async {
      if (!await workspace.openPageById(page)) {
        workspace.report('This Page is no longer in the Workspace.');
      }
    };
  }

  OpenSourceTab? get _openSource {
    final workspace = this.workspace;
    if (workspace == null) return null;
    return (source, list, tab) {
      if (!workspace.openSourceTab(source, list, tab)) {
        workspace.report('This Source is no longer in the Workspace.');
      }
    };
  }

  bool get _stops =>
      item.kind == BridgeItemKind.error || item.kind == BridgeItemKind.event;

  VoidCallback? get _retry {
    final thread = state.thread;
    if (thread.readOnly) return null;
    final retryable = thread.turns.value.any(
      (turn) => turn.number == item.turn && turn.retryable,
    );
    return retryable ? () => unawaited(thread.retrySetup(item.turn)) : null;
  }

  Widget? _time(int? atMs) =>
      atMs == null ? null : MessageTime(atMs, now: state.clock());

  Widget _picture(
    BuildContext context,
    List<MarkdownPicture> pictures,
    int index,
  ) {
    final session = state.thread.session;
    String? playable(MarkdownPicture picture) => playableType(
      hostPath(picture.source) ?? Uri.tryParse(picture.source)?.path ?? '',
    );
    HostPicture? hosted(MarkdownPicture picture) =>
        switch (hostPath(picture.source)) {
          final path? when session != null && playable(picture) == null =>
            HostPicture(
              session,
              '${item.id} $path',
              (session) => session.fileMedia(path),
            ),
          _ => null,
        };
    final (:source, :name) = pictures[index];
    if (playable(pictures[index]) case final type?) {
      final path = hostPath(source);
      if (path == null || session == null) {
        return PictureUnavailable(name, what: mediaUnavailable(type));
      }
      return MediaTile(
        key: ValueKey((item.id, path)),
        name: name.isEmpty ? path.split(RegExp(r'[/\\]')).last : name,
        type: type,
        load: () async => (await session.fileMedia(path)).bytes,
        onDownload: () => unawaited(state.thread.downloadMedia(path)),
      );
    }
    final size = item.facts.value.sizes
        .where((size) => size.source == source)
        .firstOrNull;
    return PictureView(
      name: name,
      picture: hosted(pictures[index]),
      bound: _pictureBound,
      size: size == null
          ? null
          : Size(size.width.toDouble(), size.height.toDouble()),
      onOpen: () => unawaited(
        showImageViewer(
          context,
          index: pictures.take(index).map(hosted).nonNulls.length,
          images: () => [
            for (final each in pictures)
              if (hosted(each) case final picture?)
                (
                  name: each.name,
                  picture: picture,
                  onDraw: null,
                  onDownload: () => unawaited(
                    state.thread.downloadMedia(hostPath(each.source)!),
                  ),
                ),
          ],
        ),
      ),
    );
  }

  Widget _markdown(BuildContext context, String text, {bool cites = false}) {
    final workspace = this.workspace;
    return MarkdownView(
      text: text,
      chat: true,
      onCite: cites ? _cite : null,
      askAside: cites ? _askAside : null,
      runnable: item.outcome.value != null && !state.thread.readOnly,
      picture: (pictures, index) => _picture(context, pictures, index),
      embed: workspace == null
          ? null
          : (page, block, link) => AppEmbed(
              state: workspace,
              page: page,
              block: block,
              link: link,
            ),
      openPage: _openPage,
      openCode: openCode,
      openSource: _openSource,
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final thread = state.thread;
    final prose = Theme.of(context).textTheme.bodyLarge;
    return ListenableBuilder(
      listenable: Listenable.merge([
        item.text,
        item.outcome,
        item.render,
        item.sent,
        item.steer,
        item.facts,
        if (_stops) thread.turns,
      ]),
      builder: (context, _) {
        final text = item.text.value;
        if (item.sent.value case final sent?) {
          return Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: WsMetrics.space1,
            children: [
              Text(
                'T3 Code',
                style: smallStyle(ws.textMuted, WsMetrics.fwMedium),
              ),
              _markdown(context, sent),
            ],
          );
        }
        if ((item.render.value, thread.linked) case (_?, final linked?)) {
          return Text(
            'Open this thread on ${linked.label} to see this visual.',
            style: smallStyle(ws.textMuted),
          );
        }
        if (item.render.value case final render?) {
          return HtmlRenderRow(
            key: ValueKey(render.attachmentId),
            render: render,
            load: () async {
              final session = thread.session;
              if (session == null) throw StateError('No thread is open.');
              return session.htmlRenderPage(render.attachmentId, render.title);
            },
            view: renderView,
          );
        }
        if (item.opening != BridgeOpening.none && text.isEmpty) {
          return OpeningLine(state: state, item: item);
        }
        return switch (item.kind) {
          BridgeItemKind.userMessage => HoverActions(
            end: true,
            message: Column(
              crossAxisAlignment: CrossAxisAlignment.end,
              children: [
                if ((rowOrderIn(text), workspace) case (
                  final order?,
                  final workspace?,
                ))
                  RowRunLine(order, workspace: workspace, state: state),
                if (!continuesSteer)
                  if (item.steer.value case final steer?) _SteerMarker(steer),
                if (item.facts.value.files.isNotEmpty)
                  Padding(
                    padding: EdgeInsets.only(
                      bottom: text.trim().isEmpty ? 0 : WsMetrics.space1,
                    ),
                    child: ConstrainedBox(
                      constraints: BoxConstraints(
                        maxWidth: context.look.chatWidth.bubble,
                      ),
                      child: SentFiles(
                        state: state,
                        files: item.facts.value.files,
                      ),
                    ),
                  ),
                if (text.trim().isNotEmpty || item.facts.value.files.isEmpty)
                  Align(
                    alignment: Alignment.centerRight,
                    child: Container(
                      constraints: BoxConstraints(
                        maxWidth: context.look.chatWidth.bubble,
                      ),
                      padding: const EdgeInsets.symmetric(
                        horizontal: WsMetrics.space5,
                        vertical: WsMetrics.space4,
                      ),
                      decoration: roundedBox(ws.hover),
                      child: FoldedText(
                        color: ws.hover,
                        child: _sentText(text, prose),
                      ),
                    ),
                  ),
              ],
            ),
            actions: [
              if (item.routine case final routine? when !thread.readOnly)
                OpenAutomation(
                  onOpen: () => state.taskAsked.value = (
                    address: thread.address,
                    task: routine,
                  ),
                ),
              ?_time(item.facts.value.atMs),
              if (!thread.readOnly)
                LiquidIconButton(
                  icon: LucideIcons.pencil,
                  tooltip: 'Edit from here',
                  onPressed: () =>
                      unawaited(confirmRevert(context, thread, item.turn)),
                ),
              CopyMessage(text),
              if (_promptLink case final link? when !thread.readOnly)
                CopyPromptLink(link),
            ],
          ),
          BridgeItemKind.assistantMessage => switch (replyPlace) {
            null => _markdown(context, text, cites: !thread.readOnly),
            final place => HoverActions(
              end: false,
              alwaysVisible: place.alwaysVisible,
              message: _markdown(context, text, cites: !thread.readOnly),
              actions: [
                CopyMessage(text),
                if (item.outcome.value != null) ...[
                  if (!thread.readOnly) ...[
                    LiquidIconButton(
                      icon: LucideIcons.gitFork,
                      tooltip: 'Fork from this response',
                      onPressed: () => unawaited(thread.fork(item.turn)),
                    ),
                    LiquidIconButton(
                      icon: LucideIcons.reply,
                      tooltip: 'Reply to this response',
                      onPressed: _reply,
                    ),
                  ],
                  ?_time(
                    item.facts.value.atMs ??
                        (place.last ? _endedAt(state, item.turn) : null),
                  ),
                ],
              ],
            ),
          },
          BridgeItemKind.reasoning => ReasoningRow(item: item),
          BridgeItemKind.systemNotice => WarningNotice(
            text,
            info: !item.warning,
          ),
          BridgeItemKind.error => _ErrorRow(text: text, onRetry: _retry),
          BridgeItemKind.taskList => TaskListRow(item: item),
          BridgeItemKind.proposedPlan => PlanCard(text: text, state: state),
          BridgeItemKind.event => EventRow(
            state: state,
            item: item,
            onOpenThread: thread.readOnly
                ? null
                : (id, [intent]) =>
                      unawaited(thread.openRelated(id, intent: intent)),
            onRetry:
                item.facts.value.event?.kind == BridgeChatEventKind.interrupted
                ? _retry
                : null,
          ),
          _ => ToolRow(item: item, output: thread.commandOutput),
        };
      },
    );
  }
}

class _SteerMarker extends StatelessWidget {
  const _SteerMarker(this.steer);

  final BridgeSteer steer;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final waiting = steer.waiting;
    return Tooltip(
      message: waiting
          ? 'Waiting for the agent to read this. It reads steers between steps, after a running command finishes.'
          : steer.promoted
          ? 'Originally queued, then promoted to steer the active turn'
          : 'Steered the active turn',
      child: Padding(
        padding: const EdgeInsets.only(bottom: WsMetrics.space1),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space1,
          children: [
            Icon(LucideIcons.redo2, size: 12, color: ws.textMuted),
            Text(
              waiting ? 'Steer · waiting to be read' : 'Steer',
              style: smallStyle(ws.textMuted),
            ),
          ],
        ),
      ),
    );
  }
}

int? _endedAt(SessionState state, int turn) => state.thread.turns.value
    .where((item) => item.number.toInt() == turn)
    .firstOrNull
    ?.endedMs
    ?.toInt();

class _ErrorRow extends StatelessWidget {
  const _ErrorRow({required this.text, this.onRetry});

  final String text;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) => WarningNotice(
    _errorMessage(text),
    danger: true,
    actions: [
      if (onRetry != null)
        SecondaryButton(
          icon: LucideIcons.rotateCcw,
          label: 'Retry',
          onPressed: onRetry,
        ),
    ],
  );

  static String _errorMessage(String text) {
    try {
      if (jsonDecode(text) case {'error': {'message': final String message}}
          when message.trim().isNotEmpty) {
        return message;
      }
    } on FormatException catch (_) {}
    return text;
  }
}
