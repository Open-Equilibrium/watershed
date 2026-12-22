import '../rust/api/session.dart';

BridgeModel? modelOf(
  List<BridgeProvider> providers,
  BridgeModelChoice choice,
) => providers
    .where((provider) => provider.instance == choice.instance)
    .expand((provider) => provider.models)
    .where((model) => model.id == choice.model)
    .firstOrNull;

String modelNameOf(List<BridgeProvider> providers, BridgeModelChoice choice) =>
    modelOf(providers, choice)?.name ?? choice.model;
