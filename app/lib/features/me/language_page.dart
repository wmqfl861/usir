// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/settings.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../common/common.dart';
import 'l10n/me_localizations.dart';
import 'setting_rows.dart';

/// Lets the user choose the language of the app. The whole app changes at
/// once (`UsirShell`).
class LanguagePage extends StatelessWidget {
  const LanguagePage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    return CoreValue<Settings>(
      stream: (core) => core.settings().settings(),
      builder: (context, settings) => settings == null
          ? UsirPage.custom(title: texts.meLanguage, body: const PageLoading())
          : UsirPage(
              title: texts.meLanguage,
              children: [
                SettingChoices<AppLanguage?>(
                  choices: [
                    for (final language in [null, ...AppLanguage.values])
                      SettingChoice(
                        key: Key('language.${language?.name ?? 'phone'}'),
                        value: language,
                        title: languageName(texts, language),
                      ),
                  ],
                  value: settings.language,
                  onChange: (value) =>
                      CoreScope.of(context)
                          .settings()
                          .setLanguage(value: value),
                ),
              ],
            ),
    );
  }
}

/// What the choice of [language] is called; null follows the phone.
String languageName(MeLocalizations texts, AppLanguage? language) =>
    switch (language) {
      null => texts.meLanguagePhone,
      AppLanguage.chineseSimplified => texts.meLanguageChinese,
      AppLanguage.english => texts.meLanguageEnglish,
    };
