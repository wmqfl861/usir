// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../../generated/usir_constants.g.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../../shell/website.dart';
import '../common/common.dart';
import 'address_page.dart';
import 'announcements_page.dart';
import 'l10n/account_localizations.dart';
import 'login_draft.dart';
import 'login_texts.dart';
import 'server_page.dart';

/// The first page on a phone without an account: which server, and which way
/// to sign up or log in there. Both are the same to the user, who may not
/// know whether they have an account.
class WelcomePage extends StatefulWidget {
  const WelcomePage({super.key, this.reason, required this.onLoggedIn});

  /// Why there is no account on this phone, if there is something to say.
  final SessionReason? reason;

  /// Takes what a login ended with.
  final ValueChanged<LoginOutcome> onLoggedIn;

  @override
  State<WelcomePage> createState() => _WelcomePageState();
}

class _WelcomePageState extends State<WelcomePage> {
  final _lookUp = UserAction();

  /// Not disposed of: the pages that show it close only after this one has
  /// given way to the account.
  final _inviteCode = TextEditingController();
  ServerInfo? _server;
  String _name = UsirConstants.officialServerName;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _load());
  }

  @override
  void dispose() {
    _lookUp.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    if (!mounted) return;
    final auth = CoreScope.of(context).auth();
    await _lookUp.run(() async {
      final server = await auth.serverInfo(server: _name);
      if (mounted) setState(() => _server = server);
    });
  }

  Future<void> _chooseServer() async {
    final chosen = await openPage<ServerInfo>(
      context,
      ServerPage(current: _name),
    );
    if (chosen == null || !mounted) return;
    _lookUp.clear();
    setState(() {
      if (chosen.serverName != _name) _inviteCode.clear();
      _name = chosen.serverName;
      _server = chosen;
    });
  }

  void _continueWith(LoginMethod method) {
    final draft = LoginDraft(
      server: _server!,
      inviteCode: _inviteCode,
      onLoggedIn: widget.onLoggedIn,
    );
    openPage<void>(context, AddressPage(draft: draft, method: method));
  }

  @override
  Widget build(BuildContext context) {
    final server = _server;
    return Scaffold(
      body: SafeArea(
        child: ContentWidth(
          child: CustomScrollView(
            slivers: [
              SliverFillRemaining(
                hasScrollBody: false,
                child: Padding(
                  padding: const EdgeInsets.all(Gaps.xl),
                  child: Column(
                    children: [
                      const Spacer(),
                      const _Name(),
                      const Spacer(),
                      const SizedBox(height: Gaps.xl),
                      if (widget.reason == SessionReason.takeoverEnded) ...[
                        NoticeCard(
                          text: AccountLocalizations.of(context)
                              .accountTakeoverEnded,
                        ),
                        const SizedBox(height: Gaps.l),
                      ],
                      _ServerSection(
                        name: _name,
                        server: server,
                        onChoose: _chooseServer,
                      ),
                      const SizedBox(height: Gaps.l),
                      if (server == null)
                        ListenableBuilder(
                          listenable: _lookUp,
                          builder: (context, _) => _Waiting(
                            name: _name,
                            action: _lookUp,
                            onRetry: _load,
                          ),
                        )
                      else
                        _Ways(server: server, onChosen: _continueWith),
                    ],
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// The name of the app, and what it is.
class _Name extends StatelessWidget {
  const _Name();

  @override
  Widget build(BuildContext context) {
    final texts = Theme.of(context).textTheme;
    return Column(
      spacing: Gaps.s,
      children: [
        Semantics(
          header: true,
          child: Text(
            CommonLocalizations.of(context).commonAppName,
            style: texts.displaySmall,
            textAlign: TextAlign.center,
          ),
        ),
        Text(
          AccountLocalizations.of(context).accountSlogan,
          style: texts.bodyLarge!.copyWith(color: UsirColors.of(context).muted),
          textAlign: TextAlign.center,
        ),
      ],
    );
  }
}

/// The chosen server, and what its operator announces.
class _ServerSection extends StatelessWidget {
  const _ServerSection({
    required this.name,
    required this.server,
    required this.onChoose,
  });

  final String name;
  final ServerInfo? server;
  final VoidCallback onChoose;

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    final announcements = server?.announcements ?? const <Announcement>[];
    return Section(
      children: [
        SectionRow(
          key: const Key('welcome.server'),
          leading: const Icon(Icons.dns_outlined),
          title: name == UsirConstants.officialServerName
              ? texts.accountServerOfficial
              : texts.accountServerOwn,
          subtitle: name,
          onTap: onChoose,
        ),
        if (announcements.isNotEmpty)
          SectionRow(
            key: const Key('welcome.announcements'),
            leading: const Icon(Icons.campaign_outlined),
            title: texts.accountAnnouncements,
            subtitle: announcementTitle(announcements.first),
            onTap: () => openPage<void>(
              context,
              AnnouncementsPage(announcements: announcements),
            ),
          ),
      ],
    );
  }
}

/// Instead of the buttons: the server has not answered yet, or cannot be
/// used.
class _Waiting extends StatelessWidget {
  const _Waiting({
    required this.name,
    required this.action,
    required this.onRetry,
  });

  final String name;
  final UserAction action;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) => switch (action.error) {
    null => const SizedBox(height: 160, child: PageLoading()),
    final error => ErrorNotice(
      error: error,
      text: serverErrorText(context, error, name),
      actions: [
        UsirButton(
          key: const Key('welcome.retry'),
          label: CommonLocalizations.of(context).commonRetry,
          rank: ButtonRank.plain,
          expand: false,
          onPressed: onRetry,
        ),
      ],
    ),
  };
}

/// The ways that the server offers, and what goes with them.
class _Ways extends StatelessWidget {
  const _Ways({required this.server, required this.onChosen});

  final ServerInfo server;
  final ValueChanged<LoginMethod> onChosen;

  /// The ways that have pages, in the order of the buttons.
  static const _order = [LoginMethod.email, LoginMethod.phone];

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    final style = Theme.of(context).textTheme.bodyMedium!
        .copyWith(color: UsirColors.of(context).muted);
    final ways = _order.where(server.loginMethods.contains).toList();
    final loginOnly = ways.where((way) => !server.signUpMethods.contains(way));
    return Column(
      spacing: Gaps.s,
      children: [
        for (final (index, way) in ways.indexed)
          UsirButton(
            key: Key('welcome.${way.name}'),
            rank: index == 0 ? ButtonRank.primary : ButtonRank.secondary,
            icon: switch (way) {
              LoginMethod.email => Icons.mail_outline,
              LoginMethod.phone => Icons.phone_iphone,
              LoginMethod.google => Icons.account_circle_outlined,
              LoginMethod.apple => Icons.apple,
              LoginMethod.key => Icons.key_outlined,
            },
            label: switch (way) {
              LoginMethod.email => texts.accountWithEmail,
              LoginMethod.phone => texts.accountWithPhone,
              _ => loginMethodName(context, way),
            },
            onPressed: () => onChosen(way),
          ),
        const SizedBox(height: Gaps.xs),
        Text(
          server.signUpMethods.isEmpty
              ? texts.accountOnlyLogIn
              : texts.accountOneWay,
          style: style,
          textAlign: TextAlign.center,
        ),
        if (server.signUpMethods.isNotEmpty && loginOnly.isNotEmpty)
          Text(
            texts.accountOnlyLogInWith(loginMethodNames(context, loginOnly)),
            style: style,
            textAlign: TextAlign.center,
          ),
        const _Terms(),
      ],
    );
  }
}

/// What the user agrees to by going on.
class _Terms extends StatelessWidget {
  const _Terms();

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    Widget link(WebsitePage page, String label) => UsirButton(
      key: Key('welcome.${page.name}'),
      label: label,
      rank: ButtonRank.plain,
      expand: false,
      onPressed: () => openWebsite(context, page),
    );
    return Column(
      children: [
        const SizedBox(height: Gaps.s),
        Text(
          texts.accountTerms,
          style: Theme.of(context).textTheme.bodySmall!
              .copyWith(color: UsirColors.of(context).muted),
          textAlign: TextAlign.center,
        ),
        Wrap(
          alignment: WrapAlignment.center,
          children: [
            link(WebsitePage.rules, texts.accountRules),
            link(WebsitePage.privacy, texts.accountPrivacy),
          ],
        ),
      ],
    );
  }
}
