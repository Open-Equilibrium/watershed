part of 'automation_editor.dart';

BridgeStep _assignStep(BridgeAssign assign) =>
    BridgeStep(kind: BridgeStepKind.assign, cells: const [], assign: assign);

BridgeNewThread _threadWith(
  BridgeNewThread now, {
  (String, String)? project,
  BridgeModelChoice? model,
  BridgePermissions? permissions,
  (String?, String?)? access,
}) => BridgeNewThread(
  root: project?.$1 ?? now.root,
  project: project?.$2 ?? now.project,
  model: model ?? now.model,
  permissions: permissions ?? now.permissions,
  role: access == null ? now.role : access.$1,
  area: access == null ? now.area : access.$2,
);

extension _AssignEditing on _AutomationEditorState {
  RowAgents? get _agents => _state.rowAgents;

  Future<void> _addAssign() async {
    final host = _agents?.hosts.firstOrNull;
    if (host == null) {
      return _state.report('Connect an agent host first.');
    }
    final assign = await _newThreadOn(host, '');
    if (!mounted) return;
    _editStep(_setup.steps.length)((_) => _assignStep(assign));
  }

  Future<BridgeAssign> _newThreadOn(AssignHost host, String task) async {
    final choices = await _choicesOn(host);
    final area = _state.tables.value.byId(_table)?.area;
    return assignNewThread(host, choices, area, task);
  }

  Future<HostChoices> _choicesOn(AssignHost host) async {
    final read = await _agents!.choicesOn(host);
    if (mounted) _update(() => _hostChoices[host.environment] = read);
    return read;
  }

  void _needChoices(BridgeAssign assign) {
    final known = _hostChoices.containsKey(assign.host);
    final host = _agents?.hosts
        .where((host) => host.environment == assign.host)
        .firstOrNull;
    if (known || host == null || !_choicesRead.add(assign.host)) return;
    afterBuild(() => unawaited(_choicesOn(host)));
  }

  Widget _assign(
    int index,
    BridgeStep step,
    _Line Function(List<Widget> children) line,
  ) {
    final edit = _editStep(index);
    final assign = step.assign!;
    final agents = _agents;
    _needChoices(assign);
    void set(BridgeAssign Function(BridgeAssign now) change) =>
        edit((now) => _assignStep(change(now!.assign!)));
    final hosts = agents?.hosts ?? const <AssignHost>[];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space4,
      children: [
        line([
          const Text('assign to'),
          Token(
            name: 'assign to $index',
            label: assign.agent?.name ?? 'a new thread',
            icon: assign.agent == null
                ? LucideIcons.messagesSquare
                : LucideIcons.bot,
            reference: true,
            choices: [
              for (final (host, agent)
                  in agents?.persistent ?? const <(AssignHost, BridgeAgent)>[])
                (
                  '${agent.title} · ${host.name}',
                  agent.id == assign.agent?.id &&
                      host.environment == assign.host,
                  () => set(
                    (now) => BridgeAssign(
                      host: host.environment,
                      hostName: host.name,
                      agent: BridgeNamedAgent(id: agent.id, name: agent.title),
                      task: now.task,
                    ),
                  ),
                ),
              (
                'a new thread',
                assign.thread != null,
                () => unawaited(_toNewThread(set, assign)),
              ),
            ],
          ),
          if (assign.thread case final thread?)
            ..._place(index, assign, thread, hosts, set),
        ]),
        if (assign.agent case final agent?)
          _Line(keyword: 'with', children: [_ownSettings(assign, agent.id)]),
        if (assign.thread case final thread?) ...[
          _settings(index, assign, thread, set),
          _access(index, assign, thread, hosts, set),
        ],
        _Line(keyword: 'to do', children: [_task(index, assign, set)]),
        if (_warning(assign) case final warning?)
          WarningNotice(
            warning,
            actions: [
              if (agents?.hosted(assign) case final hosted?)
                SecondaryButton(
                  label: 'Open ${hosted.title}',
                  onPressed: () {
                    widget.onClose();
                    agents!.show(hosted);
                  },
                ),
            ],
          ),
      ],
    );
  }

  Future<void> _toNewThread(
    void Function(BridgeAssign Function(BridgeAssign now)) set,
    BridgeAssign now,
  ) async {
    final hosts = _agents!.hosts;
    final host =
        hosts.where((host) => host.environment == now.host).firstOrNull ??
        hosts.firstOrNull;
    if (host == null) return _state.report('Connect an agent host first.');
    final next = await _newThreadOn(host, now.task);
    if (mounted) set((_) => next);
  }

  List<Widget> _place(
    int index,
    BridgeAssign assign,
    BridgeNewThread thread,
    List<AssignHost> hosts,
    void Function(BridgeAssign Function(BridgeAssign now)) set,
  ) => [
    const Text('in'),
    Token(
      name: 'assign project $index',
      label: thread.project.isEmpty ? 'a project' : thread.project,
      reference: true,
      danger: thread.root.isEmpty,
      choices: _choices(
        _hostChoices[assign.host]?.projects ?? const <AssignProject>[],
        (project) => (project.name, project.root),
        thread.root,
        (project) => _setThread(set, project: (project.root, project.name)),
      ),
    ),
    const Text('on'),
    Token(
      name: 'assign host $index',
      label: assign.host.isEmpty ? 'an agent host' : assign.hostName,
      reference: true,
      danger: assign.host.isEmpty,
      choices: _choices(
        hosts,
        (host) => (host.name, host.environment),
        assign.host,
        (host) => unawaited(() async {
          final next = await _newThreadOn(host, assign.task);
          if (mounted) set((_) => next);
        }()),
      ),
    ),
  ];

  void _setThread(
    void Function(BridgeAssign Function(BridgeAssign now)) set, {
    (String, String)? project,
    BridgeModelChoice? model,
    BridgePermissions? permissions,
    (String?, String?)? access,
  }) => set(
    (now) => BridgeAssign(
      host: now.host,
      hostName: now.hostName,
      thread: _threadWith(
        now.thread!,
        project: project,
        model: model,
        permissions: permissions,
        access: access,
      ),
      task: now.task,
    ),
  );

  Widget _settings(
    int index,
    BridgeAssign assign,
    BridgeNewThread thread,
    void Function(BridgeAssign Function(BridgeAssign now)) set,
  ) {
    final choices = _hostChoices[assign.host];
    final (name, description) = permissionsText(thread.permissions);
    return _Line(
      keyword: 'with',
      children: [
        ModelMenu(
          key: Key('assign model $index'),
          providers: choices?.providers ?? const [],
          favorites: choices?.favorites ?? const [],
          choice: thread.model.model.isEmpty ? null : thread.model,
          onChanged: (model) => _setThread(set, model: model),
          onFavorite: (model) => unawaited(_star(assign.host, model)),
        ),
        const Text('and permissions'),
        Token(
          name: 'assign permissions $index',
          label: name,
          choices: [
            for (final mode in BridgePermissions.values)
              (
                permissionsText(mode).$1,
                mode == thread.permissions,
                () => _setThread(set, permissions: mode),
              ),
          ],
        ),
        Text(description, style: compactStyle(context.ws.textMuted)),
      ],
    );
  }

  Future<void> _star(String environment, BridgeModelFavorite model) async {
    final starred = await _agents!.star(environment, model);
    final known = _hostChoices[environment];
    if (starred == null || known == null || !mounted) return;
    _update(
      () => _hostChoices[environment] = (
        projects: known.projects,
        providers: known.providers,
        favorites: starred,
        model: known.model,
      ),
    );
  }

  Widget _access(
    int index,
    BridgeAssign assign,
    BridgeNewThread thread,
    List<AssignHost> hosts,
    void Function(BridgeAssign Function(BridgeAssign now)) set,
  ) {
    final muted = compactStyle(context.ws.textMuted);
    final host = hosts
        .where((host) => host.environment == assign.host)
        .firstOrNull;
    if (host != null && !host.local && thread.role == null) {
      return _Line(
        keyword: 'and',
        children: [
          Text(
            'no Workspace access. Only threads on this computer reach the '
            'Workspace.',
            style: muted,
          ),
        ],
      );
    }
    final area = _state.areas.value.byId(thread.area);
    return _Line(
      keyword: 'and',
      children: [
        const Text('Workspace access as'),
        Token(
          name: 'assign role $index',
          label: thread.role == null ? 'nobody' : _state.roleName(thread.role!),
          reference: thread.role != null,
          choices: [
            (
              'nobody',
              thread.role == null,
              () => _setThread(set, access: (null, null)),
            ),
            for (final role in _state.roles.value)
              (
                role.setup.name,
                role.id == thread.role,
                () => _setThread(set, access: (role.id, thread.area)),
              ),
          ],
        ),
        if (thread.role != null) ...[
          const Text('in'),
          Token(
            name: 'assign area $index',
            label: thread.area == null ? 'all areas' : area?.name ?? 'an area',
            reference: true,
            danger: thread.area != null && area == null,
            choices: [
              (
                'all areas',
                thread.area == null,
                () => _setThread(set, access: (thread.role, null)),
              ),
              ..._choices(
                _state.areas.value,
                (known) => (titled(known.name), known.id),
                thread.area,
                (known) => _setThread(set, access: (thread.role, known.id)),
              ),
            ],
          ),
          Text('until the thread is archived', style: muted),
        ],
      ],
    );
  }

  Widget _ownSettings(BridgeAssign assign, String id) {
    final agent = _agents?.hosted(assign)?.agent;
    final muted = compactStyle(context.ws.textMuted);
    if (agent == null) {
      return Text('its own settings on ${assign.hostName}', style: muted);
    }
    return Text(
      'its own settings: ${projectName(agent.root)} on ${assign.hostName}, '
      '${agent.model.model}, ${permissionsText(agent.permissions).$1}. '
      'Rows wait in its thread and are worked on one after the other.',
      style: muted,
    );
  }

  Widget _task(
    int index,
    BridgeAssign assign,
    void Function(BridgeAssign Function(BridgeAssign now)) set,
  ) {
    final ws = context.ws;
    final key = 'task $index';
    final text = _text(key, shownMessage(assign.task, _database));
    void save() {
      final stored = storedMessage(text.text, _database);
      if (stored == _setup.steps[index].assign?.task) return;
      set(
        (now) => BridgeAssign(
          host: now.host,
          hostName: now.hostName,
          agent: now.agent,
          thread: now.thread,
          task: stored,
        ),
      );
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: WsMetrics.space2,
      children: [
        TaskField(
          key: Key(key),
          controller: text,
          fields: _fields(_conditionable).toList(),
          onFocus: (focused) {
            focused ? _focused.add(key) : _focused.remove(key);
            if (!focused) save();
          },
        ),
        Row(
          children: [
            Expanded(
              child: Text(
                '{ names a field. The row goes along as data, not as '
                'instructions.',
                style: compactStyle(ws.textMuted),
              ),
            ),
            GhostButton(
              label: 'Show message',
              onPressed: () => unawaited(_showMessage(save)),
            ),
          ],
        ),
      ],
    );
  }

  Future<BridgeTestMessage?> _testMessage() async {
    await _state.settled;
    try {
      return await _state.workspace.testMessage(automation: widget.automation);
    } on Object catch (error) {
      _state.report('Liquid could not write the message: $error');
      return null;
    }
  }

  Future<BridgeTestPlan?> _testPlan() async {
    await _state.settled;
    try {
      return await _state.workspace.testPlan(automation: widget.automation);
    } on Object catch (error) {
      _state.report('Liquid did not test this Automation: $error');
      return null;
    }
  }

  Future<void> _showMessage(VoidCallback save) async {
    save();
    final shown = await _testMessage();
    if (shown != null && mounted) await showAssignMessage(context, shown);
  }

  Future<void> _test() async {
    final id = widget.automation;
    final steps = _setup.steps;
    final at = steps.indexWhere((step) => step.assign != null);
    final conditional = steps.any((step) => step.onlyIf.isNotEmpty);
    final plan = conditional ? await _testPlan() : null;
    if ((conditional && plan == null) || !mounted) return;
    if (at < 0) {
      if (plan != null && !await askTest(context, plan)) return;
      return _state.testAutomation(id);
    }
    final shown = await _testMessage();
    if (shown == null || !mounted) return;
    final test = await askAssignTest(
      context,
      shown,
      steps[at].assign!,
      others: steps.length > 1,
      plan: plan,
      notStarted: switch (plan) {
        BridgeTestPlan(failure: _?) => 'This run would stop.',
        final plan? when plan.steps[at].skipped != null =>
          'The step that starts it would be skipped.',
        _ => null,
      },
    );
    await switch (test) {
      AssignTest.withAgent => _state.testAutomation(id),
      AssignTest.withoutAgent => _state.testWithoutAgent(id),
      null => Future<void>.value(),
    };
  }

  String? _warning(BridgeAssign assign) {
    final agent = _agents?.hosted(assign)?.agent;
    final permissions = assign.thread?.permissions ?? agent?.permissions;
    if (permissions != BridgePermissions.fullAccess) return null;
    final who = agent?.title ?? 'This thread';
    final table = _table == null ? 'the Table' : tableName(_state, _table!);
    return '$who runs commands without asking. Anyone who can write in '
        '$table can put text in front of it.';
  }
}
