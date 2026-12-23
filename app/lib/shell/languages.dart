// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

/// The languages of the app; Chinese first.
const supportedLocales = [Locale('zh'), Locale('en')];

/// The tag of [language], one of [supportedLocales], for the core library
/// and the servers: the Chinese of the app is written in simplified
/// characters.
String languageTag(Locale language) =>
    language.languageCode == 'zh' ? 'zh-Hans' : language.toLanguageTag();

/// The app's language for a phone set to [preferred], in this order: the
/// first of them that the app has, whatever its region or script, and
/// English when it has none of them.
Locale chooseLocale(List<Locale>? preferred) {
  for (final locale in preferred ?? const <Locale>[]) {
    for (final supported in supportedLocales) {
      if (locale.languageCode == supported.languageCode) return supported;
    }
  }
  return const Locale('en');
}
