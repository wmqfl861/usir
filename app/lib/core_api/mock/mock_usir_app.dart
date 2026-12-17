// SPDX-License-Identifier: AGPL-3.0-only

import '../generated/api/app.dart';
import '../generated/api/auth.dart';
import '../generated/api/backup.dart';
import '../generated/api/chats.dart';
import '../generated/api/communities.dart';
import '../generated/api/diagnostics.dart';
import '../generated/api/directory.dart';
import '../generated/api/push.dart';
import '../generated/api/security.dart';
import '../generated/api/settings.dart';
import 'mock_auth.dart';
import 'mock_backup.dart';
import 'mock_chats.dart';
import 'mock_communities.dart';
import 'mock_diagnostics.dart';
import 'mock_directory.dart';
import 'mock_push.dart';
import 'mock_security.dart';
import 'mock_settings.dart';
import 'mock_support.dart';

/// The mock core: a [UsirApp] on fake data in memory, for widget tests and
/// for working on the app without the core library. It hands out one mock
/// of every interface object; tests change the state through [session],
/// [noticeList] and the mocks' own fields.
class MockUsirApp with MockOpaque implements UsirApp {
  MockUsirApp({
    SessionState session = const SessionState(phase: SessionPhase.signedOut),
    List<Notice> notices = const [],
    Map<String, LinkTarget>? links,
    MockAuthApi? auth,
    MockChatsApi? chats,
    MockCommunitiesApi? communities,
    MockDirectoryApi? directory,
    MockSettingsApi? settings,
    MockSecurityApi? security,
    MockBackupApi? backup,
    MockPushApi? push,
    MockDiagnosticsApi? diagnostics,
  }) : session = MockValue(session),
       noticeList = MockValue(notices),
       links = links ?? {},
       authApi = auth ?? MockAuthApi(),
       chatsApi = chats ?? MockChatsApi(),
       communitiesApi = communities ?? MockCommunitiesApi(),
       directoryApi = directory ?? MockDirectoryApi(),
       settingsApi = settings ?? MockSettingsApi(),
       securityApi = security ?? MockSecurityApi(),
       backupApi = backup ?? MockBackupApi(),
       pushApi = push ?? MockPushApi(),
       diagnosticsApi = diagnostics ?? MockDiagnosticsApi();

  /// The version the mock core reports.
  static const version = 'mock';

  /// What [sessionState] streams.
  final MockValue<SessionState> session;

  /// What [notices] streams.
  final MockValue<List<Notice>> noticeList;

  /// The links [openLink] knows; any other link is invalid.
  final Map<String, LinkTarget> links;

  /// What the app last told the core with [setForeground].
  bool foreground = true;

  /// What the app last told the core with [setNetwork].
  NetworkKind network = NetworkKind.unknown;

  /// The interface objects this mock hands out.
  final MockAuthApi authApi;
  final MockChatsApi chatsApi;
  final MockCommunitiesApi communitiesApi;
  final MockDirectoryApi directoryApi;
  final MockSettingsApi settingsApi;
  final MockSecurityApi securityApi;
  final MockBackupApi backupApi;
  final MockPushApi pushApi;
  final MockDiagnosticsApi diagnosticsApi;

  @override
  String coreVersion() => version;

  @override
  Stream<SessionState> sessionState() => session.stream();

  @override
  Stream<List<Notice>> notices() => noticeList.stream();

  @override
  Future<LinkTarget> openLink({required String link}) async {
    final target = links[link];
    if (target == null) throw MockErrors.invalidInput;
    return target;
  }

  @override
  void setForeground({required bool foreground}) =>
      this.foreground = foreground;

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
  SettingsApi settings() => settingsApi;

  @override
  SecurityApi security() => securityApi;

  @override
  BackupApi backup() => backupApi;

  @override
  PushApi push() => pushApi;

  @override
  DiagnosticsApi diagnostics() => diagnosticsApi;
}
