// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../generated/usir_constants.g.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/opened_links.dart';
import '../../shell/user_action.dart';
import '../../shell/website.dart';
import '../backup/backup_file_page.dart';
import '../backup/l10n/backup_localizations.dart';
import '../common/common.dart';
import '../keys/key_backup_page.dart';
import '../keys/key_page.dart';
import '../keys/key_register_page.dart';
import '../keys/key_risks_page.dart';
import '../keys/waiting_key.dart';
import 'address_page.dart';
import 'announcements_page.dart';
import 'l10n/account_localizations.dart';
import 'login_draft.dart';
import 'login_texts.dart';
import 'server_page.dart';
import 'service_page.dart';

/// The first page on a phone without an account: which server, and which way
/// to sign up or log in there. Both are the same to the user, who may not
/// know whether they have an account.
class WelcomePage extends StatefulWidget {
  const WelcomePage({
    super.key,
    this.reason,
    this.server = UsirConstants.officialServerName,
    required this.onLoggedIn,
  });

  /// Why there is no account on this phone, if there is something to say.
  final SessionReason? reason;

  /// The server that is chosen until the user takes another one.
  final String server;

  /// Takes what a login ended with.
  final ValueChanged<LoggedIn> onLoggedIn;

  @override
  State<WelcomePage> createState() => _WelcomePageState();
}

class _WelcomePageState extends State<WelcomePage> {
  final _lookUp = UserAction();

  /// Not disposed of: the pages that show it close only after this one has
  /// given way to the account.
  final _inviteCode = TextEditingController();
  ServerInfo? _server;
  late String _name = widget.server;
  WaitingKey? _waitingKey;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _load());
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _waitingKey ??= WaitingKey(CoreScope.of(context).auth());
  }

  @override
  void dispose() {
    _lookUp.dispose();
    _waitingKey?.dispose();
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
    if (chosen != null && mounted) _use(chosen);
  }

  void _use(ServerInfo server) {
    _lookUp.clear();
    setState(() {
      if (server.serverName != _name) _inviteCode.clear();
      _name = server.serverName;
      _server = server;
    });
  }

  LoginDraft get _draft => LoginDraft(
    server: _server!,
    inviteCode: _inviteCode,
    onLoggedIn: widget.onLoggedIn,
  );

  Future<void> _continueWith(LoginMethod method) async {
    final page = switch (method) {
      LoginMethod.email ||
      LoginMethod.phone => AddressPage(draft: _draft, method: method),
      LoginMethod.google => ServicePage(
        draft: _draft,
        service: LoginService.google,
      ),
      LoginMethod.apple => ServicePage(
        draft: _draft,
        service: LoginService.apple,
      ),
      LoginMethod.key => KeyPage(draft: _draft),
    };
    await openPage<void>(context, page);
    if (method == LoginMethod.key) await _waitingKey?.look();
  }

  /// Goes on with the key that waits on this phone, on the server that it is
  /// for: where its account is there already, that is one login away, and
  /// otherwise it is registered.
  Future<void> _continueWithWaitingKey(NewKey key) async {
    final auth = CoreScope.of(context).auth();
    if (key.registered()) {
      final onLoggedIn = widget.onLoggedIn;
      await auth.registerKeyIdentity();
      return onLoggedIn(const LoggedIn(LoginOutcome.existingAccount));
    }
    final server = await auth.serverInfo(server: key.serverName());
    final backedUp = await key.backedUp();
    if (!mounted) return;
    _use(server);
    await openPage<void>(
      context,
      backedUp
          ? KeyRegisterPage(draft: _draft)
          : KeyBackupPage(setup: newAccountSetup(auth, _draft, key)),
    );
    await _waitingKey?.look();
  }

  /// What to say about how the account that was here went. Nothing where the
  /// user knows: they have done it on a page that was open until then.
  String? _noticeOf(SessionReason? reason) {
    final texts = AccountLocalizations.of(context);
    return switch (reason) {
      SessionReason.takeoverEnded => texts.accountTakeoverEnded,
      SessionReason.accountDeleted => texts.accountDeletedHere,
      _ => null,
    };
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
                      if (_noticeOf(widget.reason) case final notice?) ...[
                        NoticeCard(text: notice),
                        const SizedBox(height: Gaps.l),
                      ],
                      ValueListenableBuilder(
                        valueListenable: OpenedLinks.waitingOf(context),
                        builder: (context, link, _) => link == null
                            ? const SizedBox.shrink()
                            : Padding(
                                padding: const EdgeInsets.only(bottom: Gaps.l),
                                child: NoticeCard(
                                  key: const Key('welcome.link'),
                                  text: AccountLocalizations.of(context)
                                      .accountLinkWaits,
                                ),
                              ),
                      ),
                      ListenableBuilder(
                        listenable: Listenable.merge([_lookUp, _waitingKey]),
                        builder: (context, _) => Column(
                          spacing: Gaps.l,
                          children: [
                            if (_waitingKey case final waiting?
                                when waiting.isThere)
                              WaitingKeyCard(
                                waiting: waiting,
                                onContinue: _continueWithWaitingKey,
                              ),
                            _ServerSection(
                              name: _name,
                              server: server,
                              onChoose: _chooseServer,
                            ),
                            if (server == null)
                              _Waiting(
                                name: _name,
                                action: _lookUp,
                                onRetry: _load,
                              )
                            else
                              _Ways(
                                server: server,
                                // Nothing else can be done with a key as long
                                // as one waits.
                                withKey: !(_waitingKey?.isThere ?? false),
                                onChosen: _continueWith,
                              ),
                            // Also where the server is gone for good.
                            UsirButton(
                              key: const Key('welcome.backup'),
                              label: BackupLocalizations.of(context)
                                  .backupOpenWelcome,
                              rank: ButtonRank.plain,
                              expand: false,
                              onPressed: () => openPage<void>(
                                context,
                                OpenBackupPage(onLoggedIn: widget.onLoggedIn),
                              ),
                            ),
                          ],
                        ),
                      ),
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

/// The icon and the name of the app, and what it is.
class _Name extends StatelessWidget {
  const _Name();

  @override
  Widget build(BuildContext context) {
    final texts = Theme.of(context).textTheme;
    return Column(
      spacing: Gaps.s,
      children: [
        Row(
          mainAxisSize: MainAxisSize.min,
          spacing: Gaps.m,
          children: [
            const AppMark(size: 44),
            Flexible(
              child: Semantics(
                header: true,
                namesRoute: true,
                child: Text(
                  CommonLocalizations.of(context).commonAppName,
                  style: texts.displaySmall,
                ),
              ),
            ),
          ],
        ),
        WholeText(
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
  const _Ways({
    required this.server,
    required this.withKey,
    required this.onChosen,
  });

  final ServerInfo server;

  /// Whether to offer the key identity, where [server] does.
  final bool withKey;

  final ValueChanged<LoginMethod> onChosen;

  /// The ways in the order of the buttons.
  static const _order = [
    LoginMethod.email,
    LoginMethod.phone,
    LoginMethod.google,
    LoginMethod.apple,
    LoginMethod.key,
  ];

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    final style = Theme.of(context).textTheme.bodyMedium!
        .copyWith(color: UsirColors.of(context).muted);
    final ways = [
      for (final way in _order)
        if (server.loginMethods.contains(way))
          if (way != LoginMethod.key || withKey) way,
    ];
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
              LoginMethod.google => texts.accountWithService(
                texts.accountServiceGoogle,
              ),
              LoginMethod.apple => texts.accountWithService(
                texts.accountServiceApple,
              ),
              LoginMethod.key => texts.accountWithKey,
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
            link(WebsitePage.help, texts.accountHelp),
          ],
        ),
      ],
    );
  }
}
