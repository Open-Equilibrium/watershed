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

class BlockInsertion(
  final PageViews views,
  final String? after, [
  final String? Function()? replace,
]) {
  Future<BridgeApplied> add(
    BridgeMutationKind kind, {
    String? id,
    String text = '',
    AppEntry? app,
    LinkChoice? link,
    TableChoice? picked,
    BridgeLayout layout = .table,
    String? mediaType,
    String? attachment,
  }) => views.state.turn(
    () => views.write(
      mutation(
        picked?.table == null ? kind : .addTableView,
        page: views.page,
        after: after,
        replace: replace?.call(),
        id: picked?.table == null ? id : null,
        text: app?.name ?? picked?.name ?? text,
        block: app?.id ?? picked?.table?.id,
        embed: link == null ? null : embedOf(link),
        layout: layout,
        tabs: picked?.tabs ?? const [],
        mediaType: mediaType,
        attachment: attachment,
      ),
      const [],
      inTurn: true,
    ),
  );
}

extension TemplateInsertion on PageViews {
  Future<void> insertTemplate(String template, String? after) => write(
    mutation(.insertTemplate, page: page, after: after, template: template),
    const [],
  );
}
