// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/website.dart';
import '../common/common.dart';
import 'l10n/me_localizations.dart';

/// The version of the app, where its source code is, and the licences of
/// what is in it.
class AboutPage extends StatelessWidget {
  const AboutPage({super.key});

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    final version = texts.meCoreVersion(CoreScope.of(context).coreVersion());
    return UsirPage(
      title: texts.meAbout,
      children: [
        Section(
          footer: texts.meOpenSource,
          children: [
            SectionRow(key: const Key('about.coreVersion'), title: version),
            SectionRow(
              key: const Key('about.source'),
              title: texts.meSourceCode,
              subtitle: sourceAddress.replaceFirst('https://', ''),
              onTap: () => openAddress(context, sourceAddress),
            ),
            SectionRow(
              key: const Key('about.licences'),
              title: texts.meLicences,
              onTap: () => showLicensePage(
                context: context,
                applicationName: CommonLocalizations.of(context).commonAppName,
                applicationVersion: version,
                applicationIcon: const Padding(
                  padding: EdgeInsets.all(Gaps.s),
                  child: AppMark(size: 48),
                ),
              ),
            ),
          ],
        ),
      ],
    );
  }
}
