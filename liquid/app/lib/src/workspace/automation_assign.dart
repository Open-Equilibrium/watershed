part of 'automation_editor.dart';

const _eachRow = 'each row';
const _allRows = 'all rows together';

BridgeStep _assignStep(BridgeAssign assign) =>
    BridgeStep(kind: .assign, cells: const [], assign: assign);

BridgeNewThread _threadWith(
  BridgeNewThread now, {
  (String, String)? project,
  BridgeModelChoice? model,
  BridgePermissions? permissions,
  (String?, String?)? access,
  bool? together,
}) => BridgeNewThread(
  root: project?.$1 ?? now.root,
  project: project?.$2 ?? now.project,
  model: model ?? now.model,
  permissions: permissions ?? now.permissions,
  role: access == null ? now.role : access.$1,
  area: access == null ? now.area : access.$2,
  askAccess: now.askAccess && access == null,
  together: together ?? now.together,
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

  Future<BridgeAssign> _newThreadOn(
    AssignHost host,
    String task, {
    bool askAccess = false,
    bool together = false,
  }) async {
    final choices = await _choicesOn(host);
    final area = _state.tables.value.byId(_table)?.area;
    return assignNewThread(
      host,
      choices,
      area,
      task,
      askAccess: askAccess,
      together: together,
    );
  }

  Future<HostChoices> _choicesOn(AssignHost host) async {
    final read = await _agents!.choicesOn(host);
    if (mounted) _update(() => _hostChoices[host.environment] = read);
    return read;
  }

  AssignHost? _hostFor(BridgeAssign assign) {
    final hosts = _agents?.hosts ?? const <AssignHost>[];
    return hosts.where((host) => host.environment == assign.host).firstOrNull ??
        (assign.host.isEmpty
            ? hosts.where((host) => host.local).firstOrNull ?? hosts.firstOrNull
            : null);
  }

  HostChoices? _choicesFor(BridgeAssign assign) =>
      _hostChoices[_hostFor(assign)?.environment ?? assign.host];

  void _needChoices(BridgeAssign assign) {
    final host = _hostFor(assign);
    if (host == null ||
        _hostChoices.containsKey(host.environment) ||
        !_choicesRead.add(host.environment)) {
      return;
    }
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
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space4,
      children: [
        line([
          const Text('assign to'),
          Token(
            name: 'assign to $index',
            label: switch (assign.agent) {
              BridgeNamedAgent(id: '') => 'Choose an agent',
              final agent? => agent.name,
              null => 'a new thread',
            },
            icon: assign.agent == null
                ? LucideIcons.messagesSquare
                : LucideIcons.bot,
            reference: assign.agent?.id != '',
            add: assign.agent?.id == '',
            choices: [
              for (final (host, agent)
                  in agents?.persistent ?? const <(AssignHost, BridgeAgent)>[])
                (
                  '${agent.title} · ${host.shown}',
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
        if (assign.agent case final agent? when agent.id.isNotEmpty)
          _Line(keyword: 'with', children: [_ownSettings(assign, agent.id)]),
        if (assign.thread case final thread?) ...[
          if (thread.together)
            _Line(
              keyword: '',
              children: [
                Text(
                  'Rows that one change brings share a thread, up to '
                  '${mostRowsTogether()}. Text in one row can affect the work '
                  'on the others.',
                  style: compactStyle(context.ws.textMuted),
                ),
              ],
            ),
          _settings(index, assign, thread, set),
          _access(index, assign, thread, set),
          if (_otherPairing(assign, thread) case final other?)
            WarningNotice(other)
          else if (_hostSees(assign, thread) case final seen?)
            WarningNotice(seen.text, info: !seen.warns),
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
    const Text('for'),
    Token(
      name: 'assign rows $index',
      label: thread.together ? _allRows : _eachRow,
      choices: [
        (_eachRow, !thread.together, () => _setThread(set, together: false)),
        (_allRows, thread.together, () => _setThread(set, together: true)),
      ],
      means: const [
        'A thread of its own for every row',
        'One thread for the rows one change brings',
      ],
    ),
    const Text('in'),
    Token(
      name: 'assign project $index',
      label: thread.root.isEmpty ? 'Choose a project' : thread.project,
      reference: thread.root.isNotEmpty,
      add: thread.root.isEmpty,
      choices: _choices(
        _choicesFor(assign)?.projects ?? const <AssignProject>[],
        (project) => (project.name, project.root),
        thread.root,
        (project) => _setProject(set, assign, project),
      ),
    ),
    const Text('on'),
    Token(
      name: 'assign host $index',
      label: _hostNamed(assign),
      reference: true,
      danger: assign.host.isEmpty && hosts.isEmpty,
      choices: _choices(
        hosts,
        (host) => (host.shown, host.environment),
        assign.host,
        (host) => unawaited(() async {
          final next = await _newThreadOn(
            host,
            assign.task,
            askAccess: thread.askAccess,
            together: thread.together,
          );
          if (mounted) set((_) => next);
        }()),
      ),
    ),
  ];

  bool _onLinkedHost(BridgeAssign assign) => assign.host.isEmpty
      ? !(_hostFor(assign)?.local ?? true)
      : _agents?.onLinkedHost(assign.host) ?? true;

  String _hostNamed(BridgeAssign assign) =>
      _hostFor(assign)?.shown ??
      switch (assign) {
        BridgeAssign(host: '') => 'an agent host',
        _ when _onLinkedHost(assign) => _state.hostShown(
          assign.host,
          assign.hostName,
        ),
        _ => assign.hostName,
      };

  void _setProject(
    void Function(BridgeAssign Function(BridgeAssign now)) set,
    BridgeAssign assign,
    AssignProject project,
  ) {
    final host = assign.host.isEmpty ? _hostFor(assign) : null;
    final model = _choicesFor(assign)?.model;
    _setThread(
      set,
      host: host,
      project: (project.root, project.name),
      model: assign.thread!.model.model.isEmpty ? model : null,
      access: host != null && !host.local ? (null, null) : null,
    );
  }

  void _setThread(
    void Function(BridgeAssign Function(BridgeAssign now)) set, {
    AssignHost? host,
    (String, String)? project,
    BridgeModelChoice? model,
    BridgePermissions? permissions,
    (String?, String?)? access,
    bool? together,
  }) => set(
    (now) => BridgeAssign(
      host: host?.environment ?? now.host,
      hostName: host?.name ?? now.hostName,
      thread: _threadWith(
        now.thread!,
        project: project,
        model: model,
        permissions: permissions,
        access: access,
        together: together,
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
    final choices = _choicesFor(assign);
    final (name, description) = permissionsText(thread.permissions);
    return _Line(
      keyword: 'with',
      children: [
        ModelMenu(
          key: Key('assign model $index'),
          providers: choices?.providers ?? const [],
          favorites: choices?.favorites ?? const [],
          choice: thread.model.model.isEmpty ? choices?.model : thread.model,
          onChanged: (model) => _setThread(set, model: model),
          onFavorite: (model) => unawaited(
            _star(_hostFor(assign)?.environment ?? assign.host, model),
          ),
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

  void _chooseAccess(
    void Function(BridgeAssign Function(BridgeAssign now)) set,
    BridgeNewThread thread,
    (String?, String?) access,
  ) => access.$1 != null && (thread.role, thread.area) == access
      ? unawaited(_state.choosePairing(widget.automation))
      : _setThread(set, access: access);

  String? _otherPairing(BridgeAssign assign, BridgeNewThread thread) {
    if (thread.role == null || !_onLinkedHost(assign)) return null;
    final host = _hostNamed(assign);
    return switch (_automation) {
      BridgeWorkspaceAutomation(pairing: .other) =>
        'This is another pairing of $host. Choose the access again.',
      BridgeWorkspaceAutomation(pairing: .missing, on_: true) =>
        'The access was not chosen for this pairing of $host. '
            'Choose the access again.',
      _ => null,
    };
  }

  ({String text, bool warns})? _hostSees(
    BridgeAssign assign,
    BridgeNewThread thread,
  ) {
    if (thread.role == null || !_onLinkedHost(assign)) return null;
    final area = thread.area == null
        ? null
        : titled(_state.areas.value.byId(thread.area)?.name ?? '');
    final role = _state.roles.value
        .where((role) => role.id == thread.role)
        .firstOrNull
        ?.setup;
    return hostSees(_hostNamed(assign), role, area);
  }

  Widget _access(
    int index,
    BridgeAssign assign,
    BridgeNewThread thread,
    void Function(BridgeAssign Function(BridgeAssign now)) set,
  ) {
    final muted = compactStyle(context.ws.textMuted);
    final linked = _onLinkedHost(assign);
    final access = linked
        ? _agents?.accessOn(_hostFor(assign)?.environment ?? assign.host)
        : BridgeHostAccess.ready;
    final without = withoutCalls(_hostNamed(assign), access);
    final again = _otherPairing(assign, thread) != null;
    final area = _state.areas.value.byId(thread.area);
    final first = thread.role == null
        ? _state.tables.value.byId(_table)?.area
        : thread.area;
    return _Line(
      keyword: 'and',
      children: [
        Text(thread.askAccess ? 'Workspace access' : 'Workspace access as'),
        Token(
          name: 'assign role $index',
          label: switch (thread) {
            BridgeNewThread(askAccess: true) => 'Choose an access',
            BridgeNewThread(role: final role?) => _state.roleName(role),
            _ => 'nobody',
          },
          reference: thread.role != null,
          add: thread.askAccess,
          choices: [
            (
              'nobody',
              thread.role == null && !thread.askAccess,
              () => _setThread(set, access: (null, null)),
            ),
            if (without == null)
              for (final role in _state.roles.value)
                (
                  role.setup.name,
                  role.id == thread.role && !again,
                  () => _chooseAccess(set, thread, (role.id, first)),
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
                thread.area == null && !again,
                () => _chooseAccess(set, thread, (thread.role, null)),
              ),
              ..._choices(
                _state.areas.value,
                (known) => (titled(known.name), known.id),
                again ? null : thread.area,
                (known) => _chooseAccess(set, thread, (thread.role, known.id)),
              ),
            ],
          ),
        ],
        if ([
              if (thread.role != null &&
                  !again &&
                  (access == null || access == .ready))
                'until the thread is archived${linked ? ', 7 days at most' : ''}',
              ?without,
              if (thread.role == null && without == null && linked)
                'The agent sees only the row in its message.',
            ]
            case final notes when notes.isNotEmpty)
          AddressedText(notes.join('. '), style: muted),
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
    final together = assign.thread?.together ?? false;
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
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        TaskField(
          key: Key(key),
          controller: text,
          fields: _fields(_conditionable).toList(),
          hint:
              'What should the agent do with the ${together ? 'rows' : 'row'}?',
          onFocus: (focused) {
            focused ? _focused.add(key) : _focused.remove(key);
            if (!focused) save();
          },
        ),
        Row(
          children: [
            Expanded(
              child: Text(
                '{ names a field. The ${together ? 'rows go' : 'row goes'} '
                'along as data, not as instructions.',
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
    final planned = steps.any(
      (step) => step.onlyIf.isNotEmpty || step.kind == .changeRows,
    );
    final plan = planned ? await _testPlan() : null;
    if ((planned && plan == null) || !mounted) return;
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
      .withAgent => _state.testAutomation(id),
      .withoutAgent => _state.testWithoutAgent(id),
      null => Future<void>.value(),
    };
  }

  String? _warning(BridgeAssign assign) {
    final agent = _agents?.hosted(assign)?.agent;
    final permissions = assign.thread?.permissions ?? agent?.permissions;
    if (permissions != .fullAccess) return null;
    final who = agent?.title ?? 'This thread';
    final table = _table == null ? 'the Table' : tableName(_state, _table!);
    return '$who runs commands without asking. Anyone who can write in '
        '$table can put text in front of it.';
  }
}
