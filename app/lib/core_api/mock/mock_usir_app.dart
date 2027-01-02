// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:typed_data';

import '../generated/api/app.dart';
import '../generated/api/auth.dart';
import '../generated/api/backup.dart';
import '../generated/api/chats.dart';
import '../generated/api/communities.dart';
import '../generated/api/community.dart';
import '../generated/api/diagnostics.dart';
import '../generated/api/directory.dart';
import '../generated/api/error.dart';
import '../generated/api/push.dart';
import '../generated/api/reports.dart';
import '../generated/api/security.dart';
import '../generated/api/settings.dart';
import '../generated/api/updates.dart';
import '../session.dart';
import 'mock_auth.dart';
import 'mock_backup.dart';
import 'mock_chats.dart';
import 'mock_communities.dart';
import 'mock_diagnostics.dart';
import 'mock_directory.dart';
import 'mock_push.dart';
import 'mock_reports.dart';
import 'mock_security.dart';
import 'mock_settings.dart';
import 'mock_support.dart';
import 'mock_updates.dart';

/// The errors of links that [MockUsirApp.openLink] throws besides those of
/// every module ([MockErrors]) and [MockSecurityErrors].
abstract final class MockLinkErrors {
  /// A link of ours that is not complete or not right.
  static const malformed = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_LINK_MALFORMED',
    message: 'the link is not right (mock core)',
  );

  /// The QR code of a new phone with a newer or older app.
  static const newerVersion = UsirError(
    kind: ErrorKind.unsupported,
    code: 'USIR_LINK_NEWER_VERSION',
    message: 'the two phones have different versions (mock core)',
  );
}

/// The mock core: a [UsirApp] on fake data in memory, for widget tests and
/// for working on the app without the core library. It hands out one mock
/// of every interface object; tests change the state through [session],
/// [noticeList] and the mocks' own fields.
///
/// Who is logged in, how safe the account is, the settings, the backup files
/// and the servers belong to [phone], which the mocks of [auth], [settings],
/// [security] and [backup] share, so that logging in with one of them shows
/// in the others. A test that needs more than a [SessionState] gives a
/// [MockPhone].
class MockUsirApp with MockOpaque implements UsirApp {
  MockUsirApp({
    SessionState? session,
    MockPhone? phone,
    List<Notice> notices = const [],
    Map<String, LinkTarget>? links,
    MockAuthApi? auth,
    MockChatsApi? chats,
    MockCommunitiesApi? communities,
    MockDirectoryApi? directory,
    MockReportsApi? reports,
    MockSettingsApi? settings,
    MockSecurityApi? security,
    MockBackupApi? backup,
    MockPushApi? push,
    MockDiagnosticsApi? diagnostics,
    this.updatesApi,
  }) : assert(
         session == null || phone == null,
         'the phone has a session of its own',
       ),
       phone =
           phone ??
           MockPhone(
             session:
                 session ?? const SessionState(phase: SessionPhase.signedOut),
           ),
       noticeList = MockValue(notices),
       links = links ?? {},
       authApi = auth ?? MockAuthApi(),
       chatsApi = chats ?? MockChatsApi(),
       communitiesApi = communities ?? MockCommunitiesApi(),
       directoryApi = directory ?? MockDirectoryApi(),
       reportsApi = reports ?? MockReportsApi(),
       settingsApi = settings ?? MockSettingsApi(),
       securityApi = security ?? MockSecurityApi(),
       backupApi = backup ?? MockBackupApi(),
       pushApi = push ?? MockPushApi(),
       diagnosticsApi = diagnostics ?? MockDiagnosticsApi() {
    authApi
      ..phone = this.phone
      ..ownsCommunities = () => communitiesApi.communities.any(
        (view) =>
            view.role == CommunityRole.owner &&
            view.state is! CommunityState_Dissolved,
      );
    settingsApi
      ..phone = this.phone
      ..chats = chatsApi;
    securityApi
      ..phone = this.phone
      ..onTrusted = chatsApi.trustPeer
      ..onDoubted = chatsApi.doubtPeer;
    backupApi.phone = this.phone;
    reportsApi
      ..communities = communitiesApi
      ..directory = directoryApi
      ..chats = chatsApi
      ..onSeen = () => noticeList.value = [
        for (final notice in noticeList.value)
          if (notice.kind != NoticeKind.reportDecided) notice,
      ];
  }

  /// The version the mock core reports.
  static const version = 'mock';

  /// What [authApi], [settingsApi], [securityApi] and [backupApi] share.
  final MockPhone phone;

  /// What [sessionState] streams.
  MockValue<SessionState> get session => phone.session;

  /// What [connection] streams.
  late final connectionNow = MockValue(switch (phone.session.value) {
    SessionState(phase: SessionPhase.signedIn) ||
    SessionState(isSuspended: true) => Connection.connected,
    _ => Connection.idle,
  });

  /// What [notices] streams.
  final MockValue<List<Notice>> noticeList;

  /// The pictures that [picture] gives, by address.
  final Map<String, Uint8List> pictures = {};

  /// The links and QR codes of ours that [openLink] knows, by what they
  /// open where they belong.
  final Map<String, LinkTarget> links;

  /// What [openLink] fails with, by link: for example
  /// [MockLoginErrors.serviceFailed] for the answer of a login service.
  final Map<String, UsirError> linkErrors = {};

  /// What the app last told the core with [setForeground].
  bool foreground = true;

  /// What the app last told the core with [setNetwork].
  NetworkKind network = NetworkKind.unknown;

  /// The interface objects this mock hands out.
  final MockAuthApi authApi;
  final MockChatsApi chatsApi;
  final MockCommunitiesApi communitiesApi;
  final MockDirectoryApi directoryApi;
  final MockReportsApi reportsApi;
  final MockSettingsApi settingsApi;
  final MockSecurityApi securityApi;
  final MockBackupApi backupApi;
  final MockPushApi pushApi;
  final MockDiagnosticsApi diagnosticsApi;

  /// There are none, unless a test wants the app from the website.
  final MockUpdatesApi? updatesApi;

  @override
  String coreVersion() => version;

  @override
  Stream<SessionState> sessionState() => session.stream();

  @override
  Stream<Connection> connection() => connectionNow.stream();

  @override
  Stream<List<Notice>> notices() => noticeList.stream();

  @override
  Future<Uint8List> picture({required String uri, required int size}) async =>
      pictures[uri] ?? (throw MockErrors.notFound);

  /// Takes links as `contracts/formats/links.md` ("入口") says: what a link
  /// in [links] does depends on [entry], of others only `http` and `https`
  /// addresses open, and what looks like one of ours is malformed.
  @override
  Future<LinkTarget> openLink({
    required String link,
    required LinkEntry entry,
  }) async {
    final text = link.trim();
    final error = linkErrors[text];
    if (error != null) throw error;
    final known = links[text];
    if (known == null && text.startsWith('usir:')) {
      throw MockLinkErrors.malformed;
    }
    final target = known ?? _web(text);
    final kind = switch (target) {
      LinkTarget_User() ||
      LinkTarget_VerifiedInPerson() ||
      LinkTarget_AnotherAccount() => LinkKind.user,
      LinkTarget_Community() => LinkKind.community,
      LinkTarget_Migration() => LinkKind.migration,
      LinkTarget_LoginCallback() => LinkKind.loginCallback,
      LinkTarget_Web() || LinkTarget_NotHere() => LinkKind.other,
    };
    switch ((entry, target)) {
      case (
        LinkEntry_InPersonScan(:final contact),
        LinkTarget_User(:final userId),
      ):
        if (userId == session.value.userId) {
          return LinkTarget.notHere(kind: kind);
        }
        if (contact != null && securityApi.accountOf(contact) != userId) {
          return LinkTarget.anotherAccount(userId: userId);
        }
        securityApi.verifyInPerson(userId);
        return LinkTarget.verifiedInPerson(userId: userId);
      case (LinkEntry_MigrationScan(), LinkTarget_Migration()):
        phone.throwServerError();
        backupApi.migrationLinks.add(text);
        return target;
      case (LinkEntry_Opened(), LinkTarget_LoginCallback(:final email))
          when phone.serviceCheck != null:
        phone.serviceCheck!.answer = phone.serviceCheck!.identity(email);
        return target;
      case (
        LinkEntry_Scan() || LinkEntry_Opened() || LinkEntry_Paste(),
        LinkTarget_User() || LinkTarget_Community() || LinkTarget_Web(),
      ):
        return target;
      default:
        return LinkTarget.notHere(kind: kind);
    }
  }

  static LinkTarget _web(String text) {
    final uri = Uri.tryParse(text);
    return uri != null &&
            (uri.isScheme('http') || uri.isScheme('https')) &&
            uri.host.isNotEmpty
        ? LinkTarget.web(url: text, host: uri.host)
        : const LinkTarget.notHere(kind: LinkKind.other);
  }

  @override
  void setForeground({required bool foreground}) =>
      this.foreground = foreground;

  /// Until this is done nothing rests.
  Future<void> Function() rest = () async {};

  /// The same when the system does not wait any longer.
  Future<void> Function() restNow = () async {};

  @override
  Future<void> restInBackground() => rest();

  @override
  Future<void> restAtOnce() => restNow();

  @override
  void setNetwork({required NetworkKind network}) => this.network = network;

  @override
  AuthApi auth() => authApi;

  @override
  ChatsApi chats() => chatsApi;

  @override
  CommunitiesApi communities() => communitiesApi;

  @override
  DirectoryApi directory() => directoryApi;

  @override
  ReportsApi reports() => reportsApi;

  @override
  SettingsApi settings() => settingsApi;

  @override
  SecurityApi security() => securityApi;

  @override
  BackupApi backup() => backupApi;

  @override
  PushApi push() => pushApi;

  @override
  DiagnosticsApi diagnostics() => diagnosticsApi;

  @override
  Future<UpdatesApi> updates({required InstalledApp installed}) async =>
      updatesApi ?? (throw MockErrors.unsupported);
}
