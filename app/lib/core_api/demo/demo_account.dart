// SPDX-License-Identifier: AGPL-3.0-only

import '../../generated/usir_constants.g.dart';
import '../generated/api/app.dart';
import '../generated/api/auth.dart';
import '../generated/api/security.dart';
import '../generated/api/settings.dart';
import '../mock/mock_security.dart';
import '../mock/mock_server.dart';
import '../mock/mock_settings.dart';
import 'demo_communities.dart';
import 'demo_people.dart';

/// The phone of [DemoPerson.me], who logs in with an email address. After
/// logging out, every other way in works, too, on the two servers of
/// [demoServers]: the code in every message is `246810`.
MockPhone demoPhone() => MockPhone(
  session: SessionState(phase: SessionPhase.signedIn, userId: DemoPerson.me.id),
  security: const SecurityState(
    keyIdentity: false,
    encryption: EncryptionState.ready,
    recovery: RecoveryState.key,
    keyReplacement: KeyReplacement.none,
    alerts: [],
  ),
  recoverySecret: demoRecoveryKey,
  loginIdentity: demoIdentity,
  profile: OwnProfile(userId: DemoPerson.me.id, name: DemoPerson.me.nickname),
  servers: demoServers(),
);

/// How [DemoPerson.me] logs in.
const demoIdentity = LoginIdentity.email(address: 'xiaoman@example.org');

/// What stands for the recovery key of [DemoPerson.me].
const demoRecoveryKey = 'demo recovery key';

/// The phones that are logged in to the account of [DemoPerson.me]: this
/// one, and an older one that they still have.
List<AccountDevice> demoDevices() => [
  AccountDevice(
    deviceId: 'DEMOPHONE',
    name: 'Pixel 9',
    thisPhone: true,
    takingOver: false,
    verified: true,
    lastSeenAtMs: demoTime(Duration.zero),
  ),
  AccountDevice(
    deviceId: 'DEMOOLD',
    name: 'iPhone 13',
    thisPhone: false,
    takingOver: false,
    verified: true,
    lastSeenAtMs: demoTime(const Duration(days: 26, hours: 3)),
  ),
];

/// The official server, with two announcements, and one that somebody else
/// runs: it asks new accounts for an invite code, `demo`, has no relay, and
/// says how to reach its operator.
List<MockServer> demoServers() => [
  MockServer(
    name: UsirConstants.officialServerName,
    accounts: {
      demoIdentity: MockAccount(
        DemoPerson.me.id,
        recovery: RecoveryState.key,
        recoverySecret: demoRecoveryKey,
      ),
    },
    announcements: demoAnnouncements(),
  ),
  MockServer(
    name: 'community.example',
    loginMethods: const [LoginMethod.email, LoginMethod.key],
    inviteCodes: {'demo'},
    retention: const ServerRetention(
      privateDays: 1,
      communityDaysDefault: 30,
      communityDaysMin: 7,
      communityDaysMax: 90,
    ),
    limits: const ServerLimits(
      ownedCommunities: 2,
      joinedCommunities: 50,
      members: 500,
      channels: 10,
      fileBytes: 20 * 1024 * 1024,
    ),
    relay: false,
    contact: const OperatorContact(
      email: 'help@community.example',
      page: 'https://community.example/help',
    ),
  ),
];

/// What the operator of the official server announces: one that the user has
/// not seen yet, and one that they have.
List<Announcement> demoAnnouncements() => [
  Announcement(
    id: 'demo-announcement',
    title: '周六凌晨升级服务器',
    body:
        '周六凌晨 2 点到 4 点升级服务器，这段时间连不上是正常的。\n'
        '两台手机都在线的私聊不受影响，其他消息升级完会补上。',
    language: 'zh',
    updatedAtMs: demoTime(const Duration(hours: 20, minutes: 12)),
    unread: true,
  ),
  Announcement(
    id: 'demo-announcement-rules',
    title: '使用规则有更新',
    body: '新版使用规则写明了举报之后多久会答复，可以在“我的”里查看。',
    language: 'zh',
    updatedAtMs: demoTime(const Duration(days: 16)),
    unread: false,
  ),
];

/// The settings as they are at first, and something of everything on the
/// phone.
MockSettingsApi demoSettingsApi() => MockSettingsApi(
  storage: StorageUse(
    messagesBytes: 86 * _mib,
    conversations: [
      ConversationStorage(
        conversationId: 'demo-channel-hiking-photos',
        kind: StoredKind.channel,
        name: '照片',
        communityName: DemoCommunity.hiking.title,
        picturesBytes: 1240 * _mib,
        filesBytes: 0,
      ),
      ConversationStorage(
        conversationId: 'demo-chat-yuan',
        kind: StoredKind.chat,
        name: DemoPerson.yuan.nickname,
        picturesBytes: 312 * _mib,
        filesBytes: 48 * _mib,
      ),
      ConversationStorage(
        conversationId: 'demo-channel-translation-files',
        kind: StoredKind.channel,
        name: '群文件',
        communityName: DemoCommunity.translation.title,
        picturesBytes: 0,
        filesBytes: 205 * _mib,
      ),
      const ConversationStorage(
        conversationId: 'demo-chat-nameless',
        kind: StoredKind.chat,
        picturesBytes: 3 * _mib,
        filesBytes: 0,
      ),
    ],
    cacheBytes: 57 * _mib,
  ),
);

const _mib = 1024 * 1024;
