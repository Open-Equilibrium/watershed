import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import 'page_views.dart';
import 'section/section_links.dart';
import 'workspace_state.dart';

typedef TableChoice = ({BridgeTable? table, String name, List<BridgeTab> tabs});

const addedBlocks = {
  BridgeBlockKind.whiteboard: BridgeMutationKind.addWhiteboardBlock,
  BridgeBlockKind.conversation: BridgeMutationKind.addConversationBlock,
  BridgeBlockKind.chart: BridgeMutationKind.addChartBlock,
  BridgeBlockKind.calculation: BridgeMutationKind.addCalculationBlock,
};

extension BlockInsertion on PageViews {
  Future<BridgeApplied> addBlock(
    BridgeMutationKind kind,
    String? after, {
    String? id,
    String? text,
  }) => write(
    mutation(kind, page: page, after: after, id: id, text: text),
    const [],
  );

  Future<void> addEmbed(LinkChoice link, String? after) => write(
    mutation(.addEmbed, page: page, after: after, embed: embedOf(link)),
    const [],
  );

  Future<void> insertTemplate(String template, String? after) => write(
    mutation(.insertTemplate, page: page, after: after, template: template),
    const [],
  );

  Future<void> addAppView(AppEntry app, String? after) => write(
    mutation(
      .addAppView,
      page: page,
      after: after,
      block: app.id,
      text: app.name,
    ),
    const [],
  );

  Future<BridgeApplied> addTable(
    TableChoice? picked,
    BridgeLayout layout,
    String? after, {
    String? id,
  }) => write(switch (picked) {
    (table: final table?, :final tabs, :final name) => mutation(
      .addTableView,
      page: page,
      after: after,
      block: table.id,
      text: name,
      tabs: tabs,
    ),
    _ => mutation(
      .addDatabaseBlock,
      page: page,
      after: after,
      text: picked?.name ?? '',
      layout: layout,
      id: id,
    ),
  }, const []);
}
