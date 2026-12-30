// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../common/common.dart';
import 'l10n/account_localizations.dart';

/// How to reach the operator of [server], in the operator's own words: text
/// that a tap copies, and nothing that opens. Nobody has checked whose
/// address it is, and whoever got into the operator's account can change it,
/// so the app says there what no operator needs.
class OperatorContactSection extends StatelessWidget {
  const OperatorContactSection({super.key, required this.server});

  /// The server.
  final ServerInfo server;

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    final OperatorContact(:email, :page) = server.contact;
    final title = texts.accountContactTitle(server.serverName);
    if (email == null && page == null) {
      return NoticeCard(title: title, text: texts.accountContactNone);
    }
    return Section(
      title: title,
      footer: texts.accountContactText,
      children: [
        if (email != null)
          CopyRow(title: texts.accountMethodEmail, value: email),
        if (page != null) CopyRow(title: texts.accountContactPage, value: page),
      ],
    );
  }
}

/// The same for the server of the account on this phone, on a page that
/// sends the user to the operator of [server]. Nothing if that is another
/// server: the phone asks none but its own.
class OwnOperatorContact extends StatelessWidget {
  const OwnOperatorContact({super.key, required this.server});

  /// The name of the server whose operator the page means.
  final String server;

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.settings().server(),
    builder: (context, own) => own?.serverName == server
        ? OperatorContactSection(server: own!)
        : const SizedBox.shrink(),
  );
}
