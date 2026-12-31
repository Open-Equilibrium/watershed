import '../rust/api/session.dart';

BridgeProvider? providerOf(
  Iterable<BridgeProvider> providers,
  String? instance,
) => providers.where((provider) => provider.instance == instance).firstOrNull;

BridgeModel? modelOf(
  List<BridgeProvider> providers,
  BridgeModelChoice? choice,
) => providers
    .where((provider) => provider.instance == choice?.instance)
    .expand((provider) => provider.models)
    .where((model) => model.id == choice?.model)
    .firstOrNull;

String modelNameOf(List<BridgeProvider> providers, BridgeModelChoice choice) =>
    modelOf(providers, choice)?.name ?? choice.model;

String permissionName(BridgePermissions mode) => switch (mode) {
  .supervised => 'Supervised',
  .autoAcceptEdits => 'Auto-accept edits',
  .auto => 'Auto',
  .fullAccess => 'Full Access',
};
