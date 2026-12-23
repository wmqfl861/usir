// SPDX-License-Identifier: AGPL-3.0-only

// The mock of SettingsApi keeps the settings, the profile and the storage
// as core/usir-ffi/src/api/settings.rs documents, together with the account
// that they belong to.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_settings.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

Matcher _throwsUsir(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

void main() {
  test('the settings change one by one', () async {
    final core = MockUsirApp(phone: MockPhone.regular());
    final settings = core.settings();
    expect(await settings.settings().first, MockSettingsApi.defaults);
    await settings.setNeverServer(value: true);
    await settings.setHideIp(value: true);
    await settings.setAcceptNudges(value: false);
    await settings.setRequestsFromCommunities(value: false);
    await settings.setNotificationContent(
      value: NotificationContent.senderAndText,
    );
    await settings.setLanguage(value: AppLanguage.english);
    await settings.setAppLock(value: true);
    expect(
      await settings.settings().first,
      const Settings(
        neverServer: true,
        hideIp: true,
        acceptNudges: false,
        requestsFromCommunities: false,
        notificationContent: NotificationContent.senderAndText,
        language: AppLanguage.english,
        appLock: true,
      ),
    );
    // They are the defaults of the private chats.
    expect(core.chatsApi.neverServerByDefault, isTrue);
    expect(core.chatsApi.hideIpByDefault, isTrue);
    await settings.setLanguage();
    expect((await settings.settings().first).language, isNull);
  });

  test('those of the phone outlive the account', () async {
    final core = MockUsirApp(phone: MockPhone.regular());
    final settings = core.settings();
    await settings.setAppLock(value: true);
    await settings.setLanguage(value: AppLanguage.english);
    await settings.setNeverServer(value: true);
    await core.auth().logOut(keepMessages: false);
    expect(
      await settings.settings().first,
      const Settings(
        neverServer: false,
        hideIp: false,
        acceptNudges: true,
        requestsFromCommunities: true,
        notificationContent: NotificationContent.nameOnly,
        language: AppLanguage.english,
        appLock: true,
      ),
    );
    await settings.setAppLock(value: false);
    await expectLater(
      settings.setNeverServer(value: true),
      _throwsUsir('USIR_CLIENT_NO_SESSION', ErrorKind.unauthorized),
    );
  });

  test('"hide IP" needs a relay', () async {
    final core = MockUsirApp(
      phone: MockPhone.regular(
        servers: [MockServer(name: 'usir.test', relay: false)],
      ),
    );
    await expectLater(
      core.settings().setHideIp(value: true),
      _throwsUsir('USIR_CHAT_NO_RELAY', ErrorKind.forbidden),
    );
    await core.settings().setHideIp(value: false);
  });

  test('the profile is on the server', () async {
    final core = MockUsirApp(phone: MockPhone.regular());
    final settings = core.settings();
    final userId = core.session.value.userId!;
    expect(await settings.ownProfile().first, OwnProfile(userId: userId));
    await settings.setName(name: ' 林小满 ');
    await settings.setAvatar(path: '/cache/me.png');
    final profile = (await settings.ownProfile().first)!;
    expect(profile.name, '林小满');
    expect(profile.avatar, startsWith('mxc://'));

    for (final name in ['', '  ', 'x' * 65]) {
      await expectLater(
        settings.setName(name: name),
        _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
      );
    }
    core.settingsApi.unsupportedPictures.add('/cache/me.txt');
    await expectLater(
      settings.setAvatar(path: '/cache/me.txt'),
      _throwsUsir('USIR_SETTINGS_PICTURE_UNSUPPORTED', ErrorKind.invalidInput),
    );
    core.phone.serverError = MockErrors.offline;
    await expectLater(
      settings.setName(name: 'x'),
      _throwsUsir('USIR_CLIENT_NETWORK', ErrorKind.network),
    );
    core.phone.serverError = null;

    // It is there again after the next login.
    await core.auth().logOut(keepMessages: false);
    expect(await settings.ownProfile().first, isNull);
    core.phone.signIn(userId);
    expect(await settings.ownProfile().first, profile);
    await settings.setName();
    await settings.setAvatar();
    expect(await settings.ownProfile().first, OwnProfile(userId: userId));
  });

  test('the server is that of the account, with what is new on it', () async {
    const first = Announcement(
      id: 'a1',
      body: '服务器周六升级',
      updatedAtMs: 1,
      unread: true,
    );
    const changed = Announcement(
      id: 'a1',
      body: '服务器周日升级',
      updatedAtMs: 2,
      unread: true,
    );
    final server = MockServer(name: 'usir.test', announcements: [first]);
    final core = MockUsirApp(phone: MockPhone(servers: [server]));
    final seen = <List<bool>?>[];
    final subscription = core.settings().server().listen(
      (info) => seen.add(info?.announcements.map((a) => a.unread).toList()),
    );
    await pumpEventQueue();
    core.phone.signIn('@umockaccountaaaa:usir.test');
    await pumpEventQueue();
    server.update(announcements: [changed]);
    // Too late: it has changed.
    await core.settings().markAnnouncementRead(
      announcementId: 'a1',
      updatedAtMs: 1,
    );
    await core.settings().markAnnouncementRead(
      announcementId: 'a1',
      updatedAtMs: 2,
    );
    await core.auth().logOut(keepMessages: false);
    await pumpEventQueue();
    await subscription.cancel();
    expect(seen, [
      null,
      [true],
      [true],
      [true],
      [false],
      null,
    ]);
  });

  test('pictures and files go when the user says so', () async {
    const chat = ConversationStorage(
      conversationId: 'chat',
      kind: StoredKind.chat,
      name: '周予安',
      picturesBytes: 300,
      filesBytes: 200,
    );
    const channel = ConversationStorage(
      conversationId: 'channel',
      kind: StoredKind.channel,
      name: '公告',
      communityName: '读书会',
      picturesBytes: 100,
      filesBytes: 0,
    );
    final core = MockUsirApp(
      phone: MockPhone.regular(),
      settings: MockSettingsApi(
        storage: const StorageUse(
          messagesBytes: 1000,
          conversations: [chat, channel],
          cacheBytes: 50,
        ),
      ),
    );
    final settings = core.settings();
    core.settingsApi.holdTasks = true;
    final task = await settings.clearFiles(
      conversationIds: ['chat', 'channel'],
      pictures: true,
      files: false,
    );
    expect((await settings.storageUse()).conversations, [chat, channel]);
    core.settingsApi.clearings.single.finish();
    await task.wait();
    await settings.clearCache();
    final left = await settings.storageUse();
    expect(left.messagesBytes, 1000);
    expect(left.cacheBytes, 0);
    expect(left.conversations, const [
      ConversationStorage(
        conversationId: 'chat',
        kind: StoredKind.chat,
        name: '周予安',
        picturesBytes: 0,
        filesBytes: 200,
      ),
    ]);
  });

  test('the app object: the connection and pictures', () async {
    final core = MockUsirApp(phone: MockPhone.regular());
    expect(await core.connection().first, Connection.connected);
    core.connectionNow.value = Connection.noNetwork;
    expect(await core.connection().first, Connection.noNetwork);
    expect(await MockUsirApp().connection().first, Connection.idle);
    await expectLater(
      core.picture(uri: 'mxc://usir.test/none', size: 64),
      _throwsUsir('USIR_CLIENT_NOT_FOUND', ErrorKind.notFound),
    );
  });
}
