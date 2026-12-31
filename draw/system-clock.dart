import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:intl/intl.dart';
import 'app_locale.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await initializeDateFormatting();
  if (Platform.isLinux) systemFormats = Platform.environment;
  runApp(MaterialApp(
    localizationsDelegates: const [EnglishNames(), ...GlobalMaterialLocalizations.delegates],
    supportedLocales: [const Locale('en'),for(final language in appLanguages)if(language!='en') Locale(language)],
    localeListResolutionCallback:(locales,_)=>appLocale(locales),
    home:Builder(builder:(context) {
      final system=Localizations.localeOf(context);
      final days = formatLocale('LC_TIME')??system;
      final clock=MediaQuery.alwaysUse24HourFormatOf(context);
      final date=DateTime(2026,12,31,14,30);
      final locale=days.toString();
      final message='Liquid system=$system days=$days 24h=$clock numeric=${DateFormat.yMd(locale).format(date)} picker=${DateFormat.yMMMd(locale).format(date)}';
      WidgetsBinding.instance.addPostFrameCallback((_) {stdout.writeln(message);exit(0);});
      return Text(message);
    })
  ));
}
