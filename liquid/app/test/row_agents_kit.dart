import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/session.dart';

const desk = 'env-desk';

const builder = BridgeNamedAgent(id: 'agent-builder', name: 'Builder');

BridgeAssign assignOf({
  bool agent = false,
  String host = desk,
  BridgePermissions permissions = BridgePermissions.supervised,
  String task = 'Fix it',
  String? role,
  String? area,
  String? effort,
}) => BridgeAssign(
  host: host,
  hostName: 'This Mac',
  agent: agent ? builder : null,
  thread: agent
      ? null
      : BridgeNewThread(
          root: '/work/acme-api',
          project: 'acme-api',
          model: BridgeModelChoice(
            instance: 'claude',
            model: 'opus',
            optionIds: const [],
            values: [?effort],
            toggleIds: const [],
          ),
          permissions: permissions,
          role: role,
          area: area,
        ),
  task: task,
);

BridgeStart startOf(
  String row, {
  String table = 't',
  bool agent = false,
  String? thread,
  String? refused,
  String host = desk,
}) => BridgeStart(
  id: '$table $row',
  automation: 'a1',
  name: 'Assign a ticket',
  table: table,
  row: row,
  title: 'Ticket $row',
  to: assignOf(agent: agent, host: host),
  thread: thread,
  assignment: 'm-$row',
  refused: refused,
);

BridgeWorker workerOf(
  String thread, {
  String row = 'r1',
  bool agent = false,
  String host = desk,
  String hostName = 'This Mac',
}) => BridgeWorker(
  host: host,
  hostName: hostName,
  thread: thread,
  title: 'Ticket $row',
  agent: agent ? builder : null,
  assignment: 'm-$row',
);
