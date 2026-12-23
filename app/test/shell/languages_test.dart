// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/shell/languages.dart';

void main() {
  test('the app speaks the first language of the phone that it has', () {
    const zh = Locale('zh');
    const en = Locale('en');
    for (final (preferred, expected) in [
      (const [Locale('zh', 'CN')], zh),
      (
        const [
          Locale.fromSubtags(
            languageCode: 'zh',
            scriptCode: 'Hant',
            countryCode: 'TW',
          ),
        ],
        zh,
      ),
      (const [Locale('en', 'GB')], en),
      (const [Locale('fr'), Locale('zh', 'CN'), Locale('en')], zh),
      (const [Locale('fr'), Locale('ja')], en),
      (const <Locale>[], en),
      (null, en),
    ]) {
      expect(chooseLocale(preferred), expected, reason: '$preferred');
    }
  });

  test('its languages have tags for the servers', () {
    expect(supportedLocales.map(languageTag), ['zh-Hans', 'en']);
  });

  test('every language of the settings is one that the app has', () {
    expect(AppLanguage.values.map(localeOf).toSet(), supportedLocales.toSet());
    expect(localeOf(null), isNull);
  });
}
