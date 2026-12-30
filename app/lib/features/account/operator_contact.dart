// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/session.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/account_localizations.dart';

/// How to reach the operator of [server], in the operator's own words: text
/// that a tap copies, and nothing that opens. Nobody has checked whose
/// address it is, and whoever got into the operator's account can change it,
/// so the app says there what no operator needs.
class OperatorContactSection extends StatelessWidget {
  const OperatorContactSection({
    super.key,
    required this.server,
    this.saysNeeds = true,
  });

  /// The server.
  final ServerInfo server;

  /// Whether to say what no operator needs. The page may have said so above
  /// what an operator wrote.
  final bool saysNeeds;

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
      footer: [
        texts.accountContactText,
        if (saysNeeds) CommonLocalizations.of(context).commonOperatorNeeds,
      ].join('\n'),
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
  const OwnOperatorContact({
    super.key,
    required this.server,
    this.saysNeeds = true,
  });

  /// The name of the server whose operator the page means.
  final String server;

  /// As in [OperatorContactSection.saysNeeds].
  final bool saysNeeds;

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.sessionState(),
    builder: (context, session) {
      final userId = session?.userId;
      if (userId == null || serverOfAccount(userId) != server) {
        return const SizedBox.shrink();
      }
      // The core library keeps up with the server only while the phone is
      // logged in. What it heard last may be from before the operator said
      // how to reach them.
      return session!.isLoggedIn
          ? _fromCore()
          : AskedOperatorContact(server: server, saysNeeds: saysNeeds);
    },
  );

  Widget _fromCore() => CoreValue(
    stream: (core) => core.settings().server(),
    builder: (context, own) => own == null
        ? const SizedBox.shrink()
        : OperatorContactSection(server: own, saysNeeds: saysNeeds),
  );
}

/// The same for [server] where nobody is logged in. This asks it when it
/// appears, for which it takes no login.
class AskedOperatorContact extends StatefulWidget {
  const AskedOperatorContact({
    super.key,
    required this.server,
    this.saysNeeds = true,
  });

  /// The name of the server.
  final String server;

  /// As in [OperatorContactSection.saysNeeds].
  final bool saysNeeds;

  @override
  State<AskedOperatorContact> createState() => _AskedOperatorContactState();
}

class _AskedOperatorContactState extends State<AskedOperatorContact>
    with AutomaticKeepAliveClientMixin {
  final _ask = UserAction();
  bool _hasAsked = false;
  ServerInfo? _info;

  /// It does not ask again when the user has been at the end of the page.
  @override
  bool get wantKeepAlive => true;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_hasAsked) return;
    _hasAsked = true;
    unawaited(_load());
  }

  @override
  void dispose() {
    _ask.dispose();
    super.dispose();
  }

  Future<void> _load() => _ask.run(() async {
    final auth = CoreScope.of(context).auth();
    final info = await auth.serverInfo(server: widget.server);
    if (mounted) setState(() => _info = info);
  });

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return ListenableBuilder(
      listenable: _ask,
      builder: (context, _) => switch ((_info, _ask.error)) {
        (final info?, _) => OperatorContactSection(
          server: info,
          saysNeeds: widget.saysNeeds,
        ),
        (_, final error?) => ErrorNotice(
          error: error,
          actions: [
            UsirButton(
              key: const Key('contact.retry'),
              label: CommonLocalizations.of(context).commonRetry,
              rank: ButtonRank.plain,
              expand: false,
              onPressed: _load,
            ),
          ],
        ),
        _ => ProgressLine(
          label: AccountLocalizations.of(context).accountContactAsking,
        ),
      },
    );
  }
}
