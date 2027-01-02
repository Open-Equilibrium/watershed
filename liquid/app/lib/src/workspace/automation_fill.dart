part of 'automation_editor.dart';

extension _FillEditing on _AutomationEditorState {
  LocalModelState get _local => _state.localModel;

  BridgeFill? get _fillNow => fillOf(_setup);

  bool get _assigns => _setup.steps.any((step) => step.assign != null);

  bool get _canFill =>
      _local.model != null &&
      _fillNow == null &&
      (_database?.fields.any(fillableField) ?? false);

  List<String>? get _offered {
    if (!_canFill ||
        _setup.steps.isNotEmpty ||
        _setup.trigger?.kind != .rowAdded) {
      return null;
    }
    final selects = _fields((field) => field.kind == .select);
    return selects.any(fillableField) ? firstFills(_database!) : null;
  }

  String? get _notYet {
    if (_fillNow == null) return null;
    final model = _local.model;
    if (model == null || !model.fits) return 'Not possible on $thisComputer';
    return model.ready ? null : 'Download the model first';
  }

  Future<void> _addFill() async {
    final database = _database!;
    final fill = firstFills(database);
    if (_automation?.on_ ?? false) {
      try {
        await _setOn(false);
      } on Object {
        return;
      }
      _state.inform(
        '“${titled(_setup.name)}” is off until you switch it on with the new '
        'step.',
      );
    }
    if (!mounted) return;
    _editStep(_setup.steps.length)(
      (_) => fillStep(
        BridgeFill(
          read: firstSources(database, fill),
          fill: fill,
          instruction: '',
          like: 10,
          unsure: .below60,
        ),
      ),
    );
  }

  Future<BridgeApplied> _setOn(bool on, [String? mark]) => _state.apply(
    mutation(
      .setAutomationOn,
      automation: widget.automation,
      on: on,
      named: [?mark],
    ),
  );

  Future<void> _switch(bool on) async {
    if (!on || !asksToSwitchOn(_setup) && _switchFailure == null) {
      return _setOn(
        on,
        on ? _automation!.mark : null,
      ).then<void>((_) {}, onError: (Object _) {});
    }
    try {
      await _askOn();
    } on Object catch (error) {
      _update(() => _switchFailure = error);
    }
  }

  Future<void> _askOn() async {
    var shown = _automation!;
    var changed = _switchFailure != null;
    if (changed) shown = await _state.automationNow(shown.id);
    while (mounted && !shown.on_) {
      final database = changed
          ? (await _state.read(
              query(.database, block: shown.setup.trigger?.table),
            )).database
          : _database;
      if (!mounted) return;
      if (_switchFailure != null) _update(() => _switchFailure = null);
      final sure = await askSwitchOn(
        context,
        setup: shown.setup,
        database: database,
        changed: changed,
      );
      if (sure == null || !mounted) return;
      final agreed = _with(shown.setup, outside: sure.outside);
      if (agreed.outside != shown.setup.outside) {
        await _write((now) => sameContent(now, shown.setup) ? agreed : now)
            .then((_) {}, onError: (Object _) {});
      }
      var now = await _state.automationNow(shown.id);
      if (now.role == shown.role && sameContent(now.setup, agreed)) {
        try {
          if ((await _setOn(true, now.mark)).action.isNotEmpty) return;
        } on Object {
          return;
        }
        now = await _state.automationNow(shown.id);
      }
      if (now.mark == shown.mark) return;
      shown = now;
      changed = true;
    }
  }

  void _setOutside(bool outside) =>
      _write((now) => _with(now, outside: outside));

  Future<void> _toggleOutside() async {
    final outside = !_setup.outside;
    final assign = _setup.steps.map((step) => step.assign).nonNulls.first;
    if (outside && !await askOutside(context, assign)) return;
    if (mounted) _setOutside(outside);
  }

  List<(IconData, String, VoidCallback)> get _fillActions => [
    if (_fillNow != null && !_editing) ...[
      (
        LucideIcons.play,
        'Test',
        () =>
            _notYet == null ? _whenAsked(_test) : _state.report('${_notYet!}.'),
      ),
      if (_assigns)
        (
          _setup.outside ? LucideIcons.squareCheck : LucideIcons.square,
          'Agents may work on rows from outside',
          () => unawaited(_toggleOutside()),
        ),
    ],
  ];

  Widget _tryIt(BridgeFill fill) {
    if (_trial.running) {
      return SecondaryButton(label: 'Stop', onPressed: _trial.stop);
    }
    final sorted = _trial.sorted ?? 0;
    final missing =
        _notYet ??
        (sorted < FillTrial.fewest
            ? 'Fill in ${FillTrial.fewest} rows yourself first'
            : null);
    return SecondaryButton(
      label: 'Try it',
      icon: LucideIcons.play,
      onPressed: missing == null
          ? () => _whenAsked(() async => _trial.run(_table!, fill))
          : null,
      disabledReason: missing,
    );
  }

  Widget _fillLines(
    int index,
    BridgeFill fill,
    _Line Function(List<Widget> children) line,
  ) {
    final table = _table;
    if (table != null) afterBuild(() => _lookAt(table, fill));
    void set({
      List<String>? read,
      List<String>? into,
      String? instruction,
      int? like,
      FillLimit? unsure,
    }) => _editStep(index)((now) {
      final fill = now!.fill!;
      return fillStep(
        BridgeFill(
          read: read ?? fill.read,
          fill: into ?? fill.fill,
          instruction: instruction ?? fill.instruction,
          like: like ?? fill.like,
          unsure: unsure ?? fill.unsure,
        ),
      );
    });
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space4,
      children: [
        line([
          const Text('fill in'),
          FieldTokens(
            name: 'fill $index',
            fields: _fields(fillableField).toList(),
            chosen: fill.fill,
            except: fill.read,
            onChanged: (fields) => set(into: fields),
            after: 'with AI',
          ),
        ]),
        _Line(
          keyword: 'from',
          children: [
            FieldTokens(
              name: 'read $index',
              fields: _fields(readableField).toList(),
              chosen: fill.read,
              except: fill.fill,
              onChanged: (fields) => set(read: fields),
            ),
          ],
        ),
        _Line(
          keyword: 'how',
          children: [_instruction(index, fill, (how) => set(instruction: how))],
        ),
        _Line(
          keyword: 'like',
          children: _like(index, fill, (like) => set(like: like)),
        ),
        _Line(
          keyword: 'not sure',
          children: [
            _unsure(index, fill, (unsure) => set(unsure: unsure)),
            if (_triedText case final text?)
              Text(text, style: compactStyle(context.ws.textMuted)),
          ],
        ),
        ..._model(),
      ],
    );
  }

  void _lookAt(String table, BridgeFill fill) {
    if (mounted) _trial.look(table, fill);
  }

  Widget _instruction(
    int index,
    BridgeFill fill,
    ValueChanged<String> onChanged,
  ) {
    final key = 'instruction $index';
    final text = _text(key, fill.instruction);
    return TaskField(
      key: Key(key),
      controller: text,
      fields: const [],
      hint: 'What each option means, in your own words',
      longest: 1_000,
      onFocus: _saveOnBlur(key, () {
        if (text.text != fill.instruction) onChanged(text.text);
      }),
    );
  }

  List<Widget> _like(int index, BridgeFill fill, ValueChanged<int> onChanged) {
    final sorted = _trial.sorted;
    final used = sorted == null || sorted > fill.like ? fill.like : sorted;
    return [
      Token(
        name: 'like $index',
        label: fill.like == 0
            ? 'no rows'
            : used == 0
            ? 'rows you filled in yourself'
            : '${plural(used, 'row')} you filled in yourself',
        choices: [
          (
            'up to 10 rows you filled in yourself',
            fill.like > 0,
            () => onChanged(10),
          ),
          ('no rows', fill.like == 0, () => onChanged(0)),
        ],
      ),
      if (fill.like > 0 && sorted != null && sorted < 10)
        Text(
          sorted == 0
              ? 'There are none yet. With 10 it gets better.'
              : 'With 10 it gets better.',
          style: compactStyle(context.ws.textMuted),
        ),
    ];
  }

  String? get _triedText {
    final sorted = _trial.sorted;
    final (done, total) = (_trial.done, _trial.total);
    if (_trial.running) return total == 0 ? 'Trying' : '$done of $total tried';
    if (sorted == null || sorted >= FillTrial.fewest) return null;
    return 'To see how often it is right, fill in ${FillTrial.fewest} rows '
        'yourself. ${switch (sorted) {
          0 => 'There are none yet.',
          1 => 'There is 1.',
          _ => 'There are $sorted.',
        }}';
  }

  Widget _unsure(
    int index,
    BridgeFill fill,
    ValueChanged<FillLimit> onChanged,
  ) {
    final counts = _table == null ? null : _trial.countsOf(_table!, fill);
    if (counts == null) {
      return UnsureToken(
        name: 'unsure $index',
        unsure: fill.unsure,
        onChanged: onChanged,
      );
    }
    return _TrialCounts(
      counts: counts,
      of: _trial.done,
      unsure: fill.unsure,
      onChanged: onChanged,
    );
  }

  List<Widget> _model() {
    final model = _local.model;
    final muted = compactStyle(context.ws.textMuted);
    final elsewhere = 'Switch the Automation on at another computer.';
    _Line line([List<Widget> more = const []]) => _Line(
      keyword: 'with',
      children: [
        const Token(name: 'local model', label: 'Local model', choices: []),
        Text('on $thisComputer', style: TextStyle(color: context.ws.textMuted)),
        ...more,
      ],
    );
    if (model == null) {
      return [line(), WarningNotice('Not possible here. $elsewhere')];
    }
    if (model.stage == .tooLittleMemory) {
      return [
        line(),
        WarningNotice(
          'Needs ${memoryOf(model.needs)} of memory, $thisComputer has '
          '${memoryOf(model.has)}. $elsewhere',
        ),
      ];
    }
    if (model.stage == .noGraphics) {
      return [
        line(),
        WarningNotice('It has no graphics chip the model can use. $elsewhere'),
      ];
    }
    if (model.stage == .missing) {
      return [
        line(),
        Container(
          padding: const .all(WsMetrics.space4),
          decoration: roundedBox(context.ws.subtle, border: context.ws.border),
          child: Column(
            crossAxisAlignment: .stretch,
            spacing: WsMetrics.space3,
            children: [
              Text(
                'Not on $thisComputer yet. ${downloadMeans(model)}',
                style: muted,
              ),
              Align(
                alignment: .centerRight,
                child: PrimaryButton(
                  label: 'Download ${gigabytes(model.bytes)}',
                  onPressed: () => unawaited(_local.load()),
                ),
              ),
            ],
          ),
        ),
      ];
    }
    if (model.ready && !_local.keepsStopping) return [line()];
    final status = modelStatus(
      _local,
      model,
      onRemove: () => unawaited(removeLocalModel(context, _local)),
    );
    final text = model.stage == .loading
        ? status.text
        : '${status.title}. ${status.text}';
    final acts = [
      for (final act in status.acts)
        if (act.label != 'Cancel' && act.label != 'Remove…') act,
    ];
    return [
      line([
        if (!status.warns) Text(text, style: muted),
        if (!status.warns) ModelButtons(acts),
      ]),
      if (status.warns) WarningNotice(text, actions: [ModelButtons(acts)]),
    ];
  }
}

class const _TrialCounts({
  required final List<({int filled, int wrong})> counts,
  required final int of,
  required final FillLimit unsure,
  required final ValueChanged<FillLimit> onChanged,
}) extends StatelessWidget {
  static const _number = 76.0;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    Widget row(Widget first, String filled, String wrong, TextStyle style) =>
        Row(
          children: [
            Expanded(child: first),
            SizedBox(
              width: _number,
              child: Text(filled, style: style),
            ),
            SizedBox(
              width: _number * 0.75,
              child: Text(wrong, style: style),
            ),
          ],
        );
    final head = smallStyle(ws.textFaint);
    return Container(
      constraints: const BoxConstraints(maxWidth: 560),
      padding: const .all(WsMetrics.space4),
      decoration: roundedBox(ws.subtle, border: ws.border),
      child: RadioGroup<FillLimit>(
        groupValue: unsure,
        onChanged: (chosen) => onChanged(chosen!),
        child: Column(
          crossAxisAlignment: .stretch,
          children: [
            row(const SizedBox.shrink(), 'Filled in', 'Wrong', head),
            for (final (at, (choice, label)) in unsureChoices.indexed)
              MergeSemantics(
                child: InkWell(
                  onTap: () => onChanged(choice),
                  child: row(
                    Row(
                      children: [
                        Radio<FillLimit>(value: choice),
                        Flexible(child: Text(label)),
                      ],
                    ),
                    '${counts[at].filled} of $of',
                    '${counts[at].wrong}',
                    uiStyle(ws.text),
                  ),
                ),
              ),
            const SizedBox(height: WsMetrics.space3),
            Text(
              'Tried on the $of rows you sorted yourself. New rows can turn '
              'out differently.',
              style: compactStyle(ws.textMuted),
            ),
          ],
        ),
      ),
    );
  }
}
