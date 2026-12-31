part of 'section_editor.dart';

extension on _PageMentions {
  String? handle(AgentName name) {
    final known = state.rowAgents?.known.value;
    return known?.host != name.host
        ? null
        : known?.agents.where((a) => a.id == name.id).firstOrNull?.name;
  }

  String draft(AgentName name) =>
      'ask ${editor.widget.comments?.page} ${name.key}';

  Widget agentChip(String target, TextStyle style) {
    final name = agentName(target);
    final agents = state.rowAgents;
    return ListenableBuilder(
      listenable: Listenable.merge([
        agents?.known,
        agents?.session.agents.list,
      ]),
      builder: (context, _) {
        final live = localAgent(state, name.host, name.id)?.agent;
        final label = live?.title ?? name.title;
        if (agents?.known.value?.host == name.host && handle(name) == null) {
          return Text(
            name.title,
            style: style.copyWith(color: context.ws.textFaint),
          );
        }
        return Row(
          mainAxisSize: .min,
          spacing: 4,
          children: [
            AgentIcon(
              title: label,
              icon: live?.icon ?? '',
              size: style.fontSize ?? 16,
            ),
            Flexible(
              child: Text(
                label,
                style: style.copyWith(color: context.ws.accent),
                maxLines: 1,
                overflow: .ellipsis,
              ),
            ),
          ],
        );
      },
    );
  }

  Pos? locate(String key) {
    for (final (i, para) in editor.model.paras.indexed) {
      for (final span in para.marks) {
        final target = span.mark.url;
        if (span.mark.kind == .mention &&
            target != null &&
            target.startsWith('agent:') &&
            agentName(target).key == key) {
          return (para: i, offset: span.end);
        }
      }
    }
    return null;
  }

  Future<void> agentMenu(Pos pos, String target) async {
    final name = agentName(target);
    final local =
        handle(name) != null &&
        editor.widget.comments != null &&
        !editor.widget.comments!.closed;
    final agents = state.rowAgents;
    final live = localAgent(state, name.host, name.id);
    void at(ValueChanged<Pos> run) {
      if (locate(name.key) case final end?) run(end);
    }

    final host =
        agents?.hosts
            .where((h) => h.environment == name.host)
            .firstOrNull
            ?.shown ??
        state.hostShown(name.host, '');
    final chosen = await showContextMenu<VoidCallback>(
      editor.context,
      editor.caretRect(pos)?.bottomLeft ?? place.bottomLeft,
      (choose) => [
        if (local) ...[
          MenuRow(
            label: 'Ask ${live?.title ?? name.title}…',
            detail: state.commentDrafts.containsKey(draft(name))
                ? 'Draft'
                : null,
            onTap: () => choose(
              () => at((end) {
                editor.place(end);
                ask(target);
              }),
            ),
          ),
          MenuRow(
            label: 'Open Chat',
            onTap: live == null ? null : () => choose(() => agents!.show(live)),
            disabledReason: live == null ? 'This computer is offline' : null,
          ),
        ] else
          MenuHeading(
            agents?.known.value?.host == name.host
                ? 'This agent was removed'
                : 'On $host',
          ),
        MenuRow(
          label: 'Remove',
          onTap: () => choose(
            () => at(
              (end) => _put((para: end.para, offset: end.offset - 1), end, ''),
            ),
          ),
        ),
      ],
    );
    if (editor.mounted) chosen?.call();
  }

  void ask(String target) {
    final name = agentName(target);
    final comments = editor.widget.comments;
    final view = editor.widget.view;
    final agent = handle(name);
    if (agent == null || comments == null || comments.closed) return;
    comments.enter((
      draft: draft(name),
      initial: '@$agent ',
      denial: state.workspace.mentionDenial(
        page: comments.page,
        agent: name.id,
      ),
      quote: () => (view?.call() ?? '', name.key, quote(name)),
      current: () => handle(name) == agent && locate(name.key) != null,
    ));
  }

  List<(String, bool)> quote(AgentName name) {
    final pos = locate(name.key);
    if (pos == null) return const [];
    final para = editor.model.paras[pos.para];
    if (para.text.trim() == '\uFFFC') return const [];
    final runs = para.slice(0, para.text.length, workspace: state).runs;
    return runs.map((run) {
      final mark = run.marks
          .where((m) => m.kind == .mention || m.kind == .value)
          .firstOrNull;
      final target = mark?.url ?? '';
      if (target.startsWith('page:')) return (target.substring(5), true);
      if (mark?.kind == .value) return ('', true);
      final shown = target.startsWith('date:')
          ? mentionDay(DateTime.parse(target.substring(5)))
          : mark?.shown ?? '';
      return (run.text.replaceAll('\uFFFC', shown), false);
    }).toList();
  }
}
