import 'dart:async';
import 'dart:math';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/update_all_dialog.dart';
import 'package:liquid/src/rust/api/host_notices.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';

import 'fake_backend.dart';
import 'fake_host.dart';
import 'focus_kit.dart';

const _studio = 'ws://studio.local:3774';

final _dialog = find.byType(UpdateAllDialog);
final _pill = find.byKey(const Key('provider-update'));

Iterable<String> _texts(Finder within) => find
    .descendant(of: within, matching: find.byType(Text))
    .evaluate()
    .map((element) => (element.widget as Text).data)
    .nonNulls;

class _Cli(final String driver, final String instance, final String name) {
  int version = 1;
  int latest = 1;
  bool enabled = true;
  UpdateState state = .idle;
  int? at;
  final asked = <Completer<void>>[];

  bool get active => state == .running;
  bool get behind => version < latest;
  (String, int, int) get group => (driver, version, latest);

  ProviderUpdate get report => ProviderUpdate(
    instance: instance,
    driver: driver,
    name: name,
    version: '1.$version.0',
    latest: '1.$latest.0',
    canUpdate: behind,
    state: state,
    finishedMs: at,
    message: state == .failed ? 'No space left.' : null,
  );
}

class _Host(final _Machine machine) extends FakeAgentHost {
  @override
  Future<void> updateProvider(String instance) =>
      machine.world.onAsked(machine, instance);
}

class _Machine(final _World world, final String? address, final String title) {
  late final clis = [
    _Cli('claudeAgent', 'claudeAgent', 'Claude $title'),
    _Cli('claudeAgent', 'claude-work', 'Claude $title'),
    _Cli('codex', 'codex', 'Codex $title'),
  ];
  late _Host host = connect();
  bool connected = true;

  _Host connect() => _Host(this)
    ..hostName = title
    ..environment = '$title-environment';

  Iterable<_Cli> get reported =>
      clis.where((cli) => cli.enabled && (cli.behind || cli.state != .idle));

  void tell() {
    if (!connected) return;
    host.noticeNews.add(
      BridgeHostNotices(updates: [for (final cli in reported) cli.report]),
    );
  }

  Map<(String, int, int), List<_Cli>> get open {
    final groups = <(String, int, int), List<_Cli>>{};
    if (!connected) return groups;
    for (final cli in reported) {
      (groups[cli.group] ??= []).add(cli);
    }
    return groups..removeWhere(
      (_, group) =>
          group.any((cli) => cli.active || cli.asked.isNotEmpty) ||
          !group.any((cli) => cli.behind),
    );
  }
}

typedef _Clicked = ({_Machine machine, _Cli cli, int version, int? at});

class _World(final WidgetTester tester, int seed) {
  final random = Random(seed);
  final log = <String>[];
  final hidden = <(String, String, int)>{};
  late final mac = _Machine(this, null, 'This Mac');
  late final studio = _Machine(this, _studio, 'Studio');
  late final machines = [mac, studio];
  late final SessionState state;
  var clock = 0;
  var byDialog = false;
  var shown = <(_Machine, (String, int, int)), List<_Cli>>{};
  var asks = <_Cli>[];
  var clicked = <_Clicked>[];

  Never _broken(String promise) => fail('$promise\n${log.join('\n')}');

  Future<void> onAsked(_Machine machine, String instance) {
    final cli = machine.clis.firstWhere((cli) => cli.instance == instance);
    final row = shown.values.where((clis) => clis.contains(cli)).firstOrNull;
    if (byDialog &&
        row != null &&
        row.any((cli) => cli.active || cli.asked.isNotEmpty)) {
      _broken('The dialog started an update that was running already.');
    }
    asks.add(cli);
    final answer = Completer<void>();
    cli.asked.add(answer);
    return answer.future;
  }

  Future<void> settle() async {
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
  }

  T pick<T>(Iterable<T> from) => from.elementAt(random.nextInt(from.length));

  Future<void> press(Finder target) async {
    await tester.tap(target);
    await settle();
  }

  Finder button(String label) => inside(_dialog, find.text(label));

  bool seen(Finder finder) => finder.evaluate().isNotEmpty;

  Map<(_Machine, (String, int, int)), List<_Cli>> get open => {
    for (final machine in machines)
      for (final MapEntry(:key, :value) in machine.open.entries)
        (machine, key): value,
  };

  void end(_Cli cli, {required bool well}) {
    if (well) cli.version = cli.latest;
    cli
      ..state = well ? .succeeded : .failed
      ..at = ++clock;
    for (final answer in cli.asked) {
      answer.complete();
    }
    cli.asked.clear();
  }

  Future<void> step() async {
    for (final before = log.length; log.length == before;) {
      await _try();
    }
  }

  Future<void> _try() async {
    final busy = [
      for (final machine in machines)
        for (final cli in machine.clis)
          if (cli.active || cli.asked.isNotEmpty) (machine, cli),
    ];
    final any = pick(machines);
    final (machine, cli) = busy.isNotEmpty && random.nextBool()
        ? pick(busy)
        : (any, pick(any.clis));
    final where = '${cli.instance} on ${machine.title}';
    switch (random.nextInt(12)) {
      case 0:
        log.add('newer ${cli.driver} for ${machine.title}');
        for (final other in machine.clis) {
          if (other.driver == cli.driver) other.latest = cli.latest + 1;
        }
        machine.tell();
      case 1:
        if (!cli.enabled || !cli.behind || cli.active || cli.asked.isNotEmpty) {
          return;
        }
        log.add('another device starts $where');
        cli.state = .running;
        machine.tell();
      case 2 || 3:
        if (cli.active) {
          final well = random.nextBool();
          log.add('$where ends, well: $well');
          end(cli, well: well);
          machine.tell();
        } else if (cli.asked.isNotEmpty) {
          log.add('$where runs');
          cli.state = .running;
          machine.tell();
        }
      case 4:
        if (studio.connected) {
          final arrived = random.nextBool();
          log.add('Studio disconnects, requests arrived: $arrived');
          for (final cli in studio.clis) {
            if (arrived && cli.asked.isNotEmpty) cli.state = .running;
            for (final answer in cli.asked) {
              answer.completeError('The connection was lost.');
            }
            cli.asked.clear();
          }
          studio.connected = false;
          state.failHost(_studio, 'offline');
        } else {
          log.add('Studio is back');
          studio
            ..connected = true
            ..host = studio.connect();
          await state.addHost(_studio, studio.host);
          studio.tell();
        }
      case 5:
        if (cli.driver != 'claudeAgent') return;
        cli.enabled = !cli.enabled || cli.active || cli.asked.isNotEmpty;
        log.add('$where enabled: ${cli.enabled}');
        machine.tell();
      case 6:
        if (!machine.connected ||
            !cli.enabled ||
            !cli.behind ||
            cli.active ||
            cli.asked.isNotEmpty) {
          return;
        }
        log.add('a second window starts $where');
        unawaited(
          state.hostNotices.update(machine.address, machine.host, cli.instance),
        );
      case 7 || 8:
        if (seen(_dialog) || !seen(_pill)) return;
        log.add('open');
        await press(inside(_pill, find.byType(Text)).first);
        shown = open;
        clicked = [];
        if (shown.isNotEmpty &&
            !seen(button('Update')) &&
            !seen(button('Retry'))) {
          _broken('The dialog does not let start what is available.');
        }
      case 9 || 10:
        for (final label in ['Update', 'Retry']) {
          if (!seen(button(label))) continue;
          final now = open;
          log.add('press $label');
          asks = [];
          byDialog = true;
          await press(button(label));
          byDialog = false;
          _Clicked click(_Machine machine, _Cli cli, int version) =>
              (machine: machine, cli: cli, version: version, at: cli.at);
          clicked = clicked.isEmpty
              ? [
                  for (final MapEntry(
                        key: (machine, (_, version, _)),
                        value: clis,
                      )
                      in shown.entries)
                    for (final cli in clis) click(machine, cli, version),
                ]
              : [
                  for (final old in clicked)
                    asks.contains(old.cli)
                        ? click(old.machine, old.cli, old.cli.version)
                        : old,
                ];
          if (label == 'Update') {
            for (final MapEntry(:key, value: clis) in shown.entries) {
              final same = now[key]?.any(clis.contains) ?? false;
              if (same && !clis.any(asks.contains)) {
                _broken('${clis.first.name} was shown and did not start.');
              }
            }
          }
          break;
        }
      case 11:
        if (seen(_dialog)) {
          log.add('close');
          await press(
            seen(button('Close')) ? button('Close') : button('Cancel'),
          );
          return;
        }
        final cross = inside(_pill, find.byType(Tooltip)).evaluate();
        if (cross.length < 2) return;
        final all = seen(
          find.byTooltip('Dismiss until there is a newer version'),
        );
        log.add('dismiss, available: $all');
        if (all) {
          hidden.addAll([
            for (final MapEntry(key: (machine, _), value: clis) in open.entries)
              for (final cli in clis) (machine.title, cli.instance, cli.latest),
          ]);
        }
        await press(find.byTooltip(RegExp('^Dismiss until')));
    }
  }

  void check() {
    final pill = seen(_pill) ? _texts(_pill).first : null;
    if (pill != null && pill.startsWith('Updates for')) {
      final news = [
        for (final MapEntry(key: (machine, _), value: clis) in open.entries)
          for (final cli in clis)
            if (cli.behind &&
                !hidden.contains((machine.title, cli.instance, cli.latest)))
              cli,
      ];
      if (news.isEmpty) _broken('"$pill" came back after it was dismissed.');
    }
    if (!seen(_dialog)) return;
    final texts = [..._texts(_dialog)];
    if (texts.contains('Failed') &&
        (pill == null || pill.startsWith('Updates for'))) {
      _broken('The dialog says failed, the notice says "$pill".');
    }
    for (final machine in machines) {
      final at = texts.indexOf(machine.title, 1);
      if (at < 0 || texts[at + 1] != 'Updated') continue;
      for (final MapEntry(key: (of, group), value: clis) in shown.entries) {
        final runs = clicked.where(
          (run) => clis.contains(run.cli) && machine.reported.contains(run.cli),
        );
        if (of == machine &&
            runs.isNotEmpty &&
            !runs.any(
              (run) =>
                  run.cli.version != run.version ||
                  run.cli.state == .succeeded && run.cli.at != run.at,
            )) {
          _broken('"Updated", but $group on ${machine.title} was not.');
        }
      }
    }
  }
}

void main() {
  testWidgets('in any order of events nothing runs twice, "Updated" is true, '
      'the notice agrees with the dialog and what was dismissed stays away', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1400, 1000));
    final shortcuts = await ShortcutController.load(
      MemoryStore(.standard()),
      FakeHost(),
    );
    for (var seed = 0; seed < 6; seed++) {
      final world = _World(tester, seed)..log.add('seed $seed');
      world.state = SessionState(world.mac.host);
      await world.state.openThread('thread-1', root: acmeRoot);
      await world.state.addHost(_studio, world.studio.host);
      await pumpApp(
        tester,
        AgentShell(
          key: ValueKey(seed),
          state: world.state,
          shortcuts: shortcuts,
        ),
      );
      for (var step = 0; step < 80; step++) {
        await world.step();
        await world.settle();
        world.check();
      }
      await tester.pumpWidget(const SizedBox());
      await tester.pump(const Duration(seconds: 4));
    }
  });
}
