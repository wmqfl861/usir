// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../design/design.dart';
import '../features/common/common.dart';
import '../generated/usir_constants.g.dart';
import 'system_services.dart';

/// The pages of the website that the app links to (`web/site/`).
enum WebsitePage {
  /// The rules of use.
  rules,

  /// The privacy policy.
  privacy,

  /// Why accounts are suspended, and how to appeal.
  appeals,

  /// Where to get the app.
  download,

  /// Answers to the usual questions, and how to write to whoever makes the
  /// app.
  help,
}

/// Where the source code of the app, the servers and the website is. The
/// website (`web/site/tools/pages.ts`) and the installer of the servers
/// (`server/deploy/install.sh`) name the same place.
const sourceAddress = 'https://github.com/wmqfl861/usir';

/// The address of [page] in the language of the app.
String websiteAddress(BuildContext context, WebsitePage page) {
  final chinese = Localizations.localeOf(context).languageCode == 'zh';
  return Uri.https(
    UsirConstants.websiteDomain,
    chinese ? '/${page.name}' : '/en/${page.name}',
  ).toString();
}

/// Opens [page] in the user's browser, or says where it is when the phone
/// has none.
Future<void> openWebsite(BuildContext context, WebsitePage page) =>
    openAddress(context, websiteAddress(context, page));

/// Opens [url], `http` or `https`, in the user's browser, or shows it when
/// the phone has none.
Future<void> openAddress(BuildContext context, String url) async {
  final opened = await SystemScope.of(context).openInBrowser(url);
  if (opened || !context.mounted) return;
  await tell(
    context,
    title: CommonLocalizations.of(context).commonNoBrowser,
    text: url,
  );
}
