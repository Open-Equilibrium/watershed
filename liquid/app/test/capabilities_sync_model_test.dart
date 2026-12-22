import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/sync.dart';
import 'package:liquid/src/rust/api/capabilities_area.dart';

import 'capabilities_host_fake.dart';

typedef _Configuration = ({
  Map<CapabilityBlock, Object> config,
  Map<CapabilityBlock, String> ids,
  Set<String> removed,
});

typedef _Held = ({Object version, String? id, Set<String> equal, bool own});

class _OnHost {
  _OnHost(Map<CapabilityBlock, Object> blocks)
    : items = {
        for (final MapEntry(:key, :value) in blocks.entries)
          key: (version: value, id: null, equal: const {}, own: true),
      };

  final Map<CapabilityBlock, _Held> items;
  final own = <String>{};
  final chosen = <CapabilityBlock, String?>{};
  String? refuses;
  int applied = 0;
}

class _World {
  _World(this.tester, int seed) : random = Random(seed) {
    model.reviews = () async => [
      if (heldBack case final block? when idAt(block) != null)
        BridgeCodeReview(code: idAt(block)!, action: 'a1', line: 1),
    ];
    for (final address in hosts) {
      final own = <CapabilityBlock, Object>{
        for (final block in blocks)
          if (random.nextBool()) block: version(),
      };
      links
        ..hosts[address] = FakeHost(own)
        ..following[address] = studio
        ..up.add(address);
      held[address] = _OnHost(own);
    }
  }

  static const hosts = [null, laptop];
  static final blocks = [codeReview, github, deploy];

  final WidgetTester tester;
  final Random random;
  final links = FakeHostLinks();
  final model = FakeArea();
  final held = <String?, _OnHost>{};
  final undo = <_Configuration>[];
  final redo = <_Configuration>[];
  final steps = <String>[];
  final failures = <Object>[];
  CapabilityBlock? heldBack;
  _Configuration? seen;
  late CapabilitiesSync sync;

  String version() => '{"command":"v${random.nextInt(3)}"}';

  T pick<T>(List<T> from) => from[random.nextInt(from.length)];

  String? idAt(CapabilityBlock block) =>
      model.config.containsKey(block) ? model.idAt(block) : null;

  _Configuration get now => (
    config: {...model.config},
    ids: {for (final block in model.config.keys) block: model.idAt(block)},
    removed: {...model.removed},
  );

  void restore(_Configuration to) {
    model
      ..config = {...to.config}
      ..ids.clear()
      ..ids.addAll(to.ids)
      ..removed.clear()
      ..removed.addAll(to.removed);
  }

  Future<void> settle() async {
    for (var i = 0; i < 5; i++) {
      await tester.pump();
    }
  }

  Future<void> start() async {
    sync = CapabilitiesSync(
      hosts: agentHosts(links, hosts: [saved('Laptop', laptop)]),
      model: model,
      folder: folder,
      failed: failures.add,
    );
    await sync.start();
    await settle();
  }

  Future<void> changing(Future<void> Function() change) async {
    final before = now;
    await change();
    if (_same(before, now)) return;
    undo.add(before);
    redo.clear();
  }

  static bool _same(_Configuration a, _Configuration b) =>
      a.config.length == b.config.length &&
      a.config.entries.every(
        (entry) =>
            sameVersion(entry.value, b.config[entry.key]) &&
            a.ids[entry.key] == b.ids[entry.key],
      );

  Future<void> edit() async {
    final taken = model.config.keys.toList();
    final free = [...blocks.where((block) => !taken.contains(block))];
    switch (random.nextInt(8)) {
      case 0 || 1 when free.isNotEmpty:
        final block = pick(free);
        steps.add('create ${block.name}');
        await changing(() async => model.create(block, version()));
      case 2 when taken.isNotEmpty:
        final block = pick(taken);
        steps.add('edit ${block.name}');
        await changing(() async => model.config[block] = version());
      case 3 when taken.isNotEmpty:
        final from = pick(taken);
        final to = [...free.where((block) => block.kind == from.kind)];
        if (to.isEmpty) return;
        steps.add('rename ${from.name} to ${to.first.name}');
        await changing(() async {
          model.config[to.first] = model.config.remove(from)!;
          model.ids[to.first] = model.ids.remove(from)!;
        });
      case 4 when taken.isNotEmpty:
        final block = pick(taken);
        steps.add('delete ${block.name}');
        await changing(() async {
          model.config.remove(block);
          model.removed.add(model.ids.remove(block)!);
        });
      case 5 || 6 when undo.isNotEmpty:
        steps.add('undo');
        redo.add(now);
        restore(undo.removeLast());
      case 7 when redo.isNotEmpty:
        steps.add('redo');
        undo.add(now);
        restore(redo.removeLast());
    }
  }

  Future<void> decide() async {
    if (sync.firstOpen case final page?) {
      final choices = [...page.hosts.where((host) => host.takeOver != null)];
      if (choices.isEmpty) return;
      final host = pick(choices);
      steps.add('take over all of ${host.name}');
      final taken = links.hosts[host.address]!.blocks;
      final agree = choices.every((choice) {
        final theirs = links.hosts[choice.address]!.blocks;
        return blocks.every((at) => sameVersion(theirs[at], taken[at]));
      });
      await changing(host.takeOver!);
      for (final from in agree ? choices : [host]) {
        for (final block in model.config.keys) {
          held[from.address]!.chosen[block] = idAt(block);
        }
      }
      return;
    }
    final address = pick(hosts);
    final differing = [
      for (final block in blocks)
        if (sync.stateOf(address, block) is Differs) block,
    ];
    if (differing.isEmpty) return;
    final block = pick(differing);
    if (random.nextBool()) {
      steps.add('take over ${block.name} from $address');
      await changing(() => sync.takeOver(address, block));
      held[address]!.chosen[block] = idAt(block);
    } else {
      steps.add('overwrite ${block.name} on $address');
      held[address]!.chosen[block] = idAt(block);
      await sync.overwriter(address, block)();
    }
  }

  Future<void> disturb() async {
    final address = pick(hosts);
    final host = links.hosts[address]!;
    switch (random.nextInt(5)) {
      case 0 || 1:
        final online = links.online(address);
        steps.add('${online ? 'lose' : 'reach'} $address');
        links.reach(address, online: !online);
      case 2:
        final refuses = held[address]!.refuses == null
            ? pick(['throws', 'fails'])
            : null;
        steps.add('$address ${refuses ?? 'writes'}');
        held[address]!.refuses = refuses;
        host
          ..setsError = refuses == 'throws' ? 'full' : null
          ..writeError = refuses == 'fails' ? 'full' : null;
      case 3:
        heldBack = pick([null, github, deploy]);
        steps.add('hold back ${heldBack?.name}');
      case 4:
        steps.add('restart');
        sync.dispose();
        for (final host in held.values) {
          host.chosen.clear();
        }
        await start();
    }
  }

  Future<void> step() async {
    count();
    switch (random.nextInt(6)) {
      case 0 || 1 || 2:
        for (var i = random.nextInt(3); i >= 0; i--) {
          await edit();
        }
        if (random.nextBool()) {
          links.during = () async {
            steps.add('while sending');
            seen = now;
            await edit();
            sync.edited();
          };
        }
      case 3 || 4:
        await decide();
      case 5:
        await disturb();
    }
    sync.edited();
    for (var i = 0; i < 2; i++) {
      await tester.pump(const Duration(milliseconds: 600));
      await settle();
      links.during = null;
      seen ??= now;
      held.forEach(check);
      seen = null;
      count();
    }
    expect(failures, isEmpty, reason: '$steps');
  }

  void count() {
    for (final MapEntry(key: address, value: host) in held.entries) {
      host.applied = links.applied.where((at) => at == address).length;
    }
  }

  bool live(String? id) =>
      id != null &&
      [
        seen!,
        now,
      ].any((at) => at.removed.contains(id) || at.ids.containsValue(id));

  bool known(_Held held) => {held.id, ...held.equal}.any(live);

  void check(String? address, _OnHost host) {
    final now = links.hosts[address]!.blocks;
    final applied =
        host.refuses == null &&
        links.applied.where((at) => at == address).length > host.applied;
    for (final block in blocks) {
      final before = host.items[block];
      final version = now[block];
      final id = seen!.config.containsKey(block) ? seen!.ids[block] : null;
      final why = '${block.name} on $address after $steps';
      final chosen = host.chosen.containsKey(block) && host.chosen[block] == id;
      if (before != null &&
          before.own &&
          !sameVersion(before.version, version)) {
        expect(chosen || known(before), isTrue, reason: 'lost $why');
      }
      if (!chosen || applied && block != heldBack) host.chosen.remove(block);
      if (version == null) {
        host.items.remove(block);
        continue;
      }
      if (applied &&
          id != null &&
          block != heldBack &&
          sameVersion(version, seen!.config[block])) {
        final own =
            host.own.contains(id) ||
            before != null && before.own && !known(before);
        if (own) host.own.add(id);
        host.items[block] = (
          version: version,
          id: id,
          equal: const {},
          own: own,
        );
        continue;
      }
      final from = before?.id;
      if (applied && id == null && live(from)) {
        fail('stays: $why');
      }
      final moved = seen!.ids.entries.any(
        (at) => at.key != block && at.value == from,
      );
      host.items[block] = (
        version: version,
        id: applied && !live(from) ? null : from,
        equal: {
          ...?before?.equal,
          if (block == heldBack && sameVersion(version, seen!.config[block]))
            id!,
        },
        own: (before?.own ?? false) && !(applied && moved),
      );
    }
    if (applied) host.own.removeWhere((id) => !live(id));
  }
}

void main() {
  testWidgets('no sequence of changes, choices and failures takes a host what '
      'it had by itself, or leaves it what a person deleted or renamed', (
    tester,
  ) async {
    for (var seed = 0; seed < 150; seed++) {
      final world = _World(tester, seed);
      await world.start();
      world.seen = world.now;
      world.held.forEach(world.check);
      world.seen = null;
      for (var step = 0; step < 60; step++) {
        world.steps.add('$seed.$step');
        await world.step();
      }
      world.sync.dispose();
    }
  });
}
