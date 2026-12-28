// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import '../generated/api/auth.dart';
import '../generated/api/error.dart';
import '../generated/api/settings.dart';
import '../generated/api/task.dart';
import 'mock_chats.dart';
import 'mock_security.dart';
import 'mock_support.dart';
import 'mock_task.dart';

/// The errors of the settings that [MockSettingsApi] throws besides those of
/// every module ([MockErrors]) and [MockChatErrors.noRelay].
abstract final class MockSettingsErrors {
  /// The file is no picture that the app knows.
  static const pictureUnsupported = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_SETTINGS_PICTURE_UNSUPPORTED',
    message: 'the file is no picture (mock core)',
  );
}

/// The mock of [SettingsApi], on fake data in memory. WP3 adds a fake here
/// for every function it gives the Rust object.
///
/// The settings and the profile are those of [phone], and the server is that
/// of its account. Tests seed [storage] and look at it again.
class MockSettingsApi with MockOpaque implements SettingsApi {
  MockSettingsApi({this.storage = emptyStorage});

  /// The settings as they are at first.
  static const defaults = Settings(
    neverServer: false,
    hideIp: false,
    acceptNudges: true,
    requestsFromCommunities: true,
    notificationContent: NotificationContent.nameOnly,
    appLock: false,
  );

  /// The longest name of an account, in characters.
  static const maxNameLength = 64;

  /// Nothing takes up space.
  static const emptyStorage = StorageUse(
    messagesBytes: 0,
    conversations: [],
    cacheBytes: 0,
  );

  /// The phone; [MockUsirApp] puts its own here.
  MockPhone phone = MockPhone();

  /// The private chats, whose defaults change with these settings;
  /// [MockUsirApp] puts its own here.
  MockChatsApi? chats;

  /// What [storageUse] answers.
  StorageUse storage;

  /// The files that [setAvatar] takes for no picture.
  final Set<String> unsupportedPictures = {};

  /// Whether [clearFiles] waits for the test, which then ends the tasks in
  /// [clearings].
  bool holdTasks = false;

  /// The tasks of [clearFiles] so far, the latest last.
  final List<MockTaskHandle> clearings = [];

  int _avatars = 0;

  /// What is left of [settings] when the account is taken off the phone:
  /// the last two belong to the phone.
  static Settings withoutAccount(Settings settings) => Settings(
    neverServer: defaults.neverServer,
    hideIp: defaults.hideIp,
    acceptNudges: defaults.acceptNudges,
    requestsFromCommunities: defaults.requestsFromCommunities,
    notificationContent: defaults.notificationContent,
    language: settings.language,
    appLock: settings.appLock,
  );

  @override
  Stream<Settings> settings() => phone.settings.stream();

  void _update({
    bool? neverServer,
    bool? hideIp,
    bool? acceptNudges,
    bool? requestsFromCommunities,
    NotificationContent? notificationContent,
    (AppLanguage?,)? language,
    bool? appLock,
  }) {
    final now = phone.settings.value;
    phone.settings.value = Settings(
      neverServer: neverServer ?? now.neverServer,
      hideIp: hideIp ?? now.hideIp,
      acceptNudges: acceptNudges ?? now.acceptNudges,
      requestsFromCommunities:
          requestsFromCommunities ?? now.requestsFromCommunities,
      notificationContent: notificationContent ?? now.notificationContent,
      language: language == null ? now.language : language.$1,
      appLock: appLock ?? now.appLock,
    );
  }

  @override
  Future<void> setNeverServer({required bool value}) async {
    phone.requireSession();
    _update(neverServer: value);
    chats?.neverServerByDefault = value;
  }

  @override
  Future<void> setHideIp({required bool value}) async {
    phone.requireSession();
    final relay = phone.ownServer?.info.value.relayAvailable ?? false;
    if (value && !relay) throw MockChatErrors.noRelay;
    _update(hideIp: value);
    chats?.hideIpByDefault = value;
  }

  @override
  Future<void> setAcceptNudges({required bool value}) async {
    phone
      ..requireSession()
      ..throwServerError();
    _update(acceptNudges: value);
  }

  @override
  Future<void> setRequestsFromCommunities({required bool value}) async {
    phone.requireSession();
    _update(requestsFromCommunities: value);
  }

  @override
  Future<void> setNotificationContent({
    required NotificationContent value,
  }) async {
    phone.requireSession();
    _update(notificationContent: value);
  }

  @override
  Future<void> setLanguage({AppLanguage? value}) async =>
      _update(language: (value,));

  @override
  Future<void> setAppLock({required bool value}) async =>
      _update(appLock: value);

  @override
  Stream<OwnProfile?> ownProfile() => phone.profile.stream();

  /// Changes the profile here and on the server.
  void _updateProfile({(String?,)? name, (String?,)? avatar}) {
    final now = phone.profile.value!;
    phone.profile.value = phone.profiles[now.userId] = OwnProfile(
      userId: now.userId,
      name: name == null ? now.name : name.$1,
      avatar: avatar == null ? now.avatar : avatar.$1,
    );
  }

  @override
  Future<void> setName({String? name}) async {
    phone.requireStanding();
    final plain = name?.trim();
    if (plain != null &&
        (plain.isEmpty || plain.runes.length > maxNameLength)) {
      throw MockErrors.invalidInput;
    }
    phone.throwServerError();
    _updateProfile(name: (plain,));
  }

  @override
  Future<void> setAvatar({String? path}) async {
    phone.requireStanding();
    if (unsupportedPictures.contains(path)) {
      throw MockSettingsErrors.pictureUnsupported;
    }
    phone.throwServerError();
    _updateProfile(
      avatar: (path == null ? null : 'mxc://usir.test/avatar${++_avatars}',),
    );
  }

  @override
  Stream<ServerInfo?> server() => Stream.multi((listener) {
    StreamSubscription<ServerInfo>? following;
    final sessions = phone.session
        .stream()
        .map((_) => phone.ownServer)
        .distinct()
        .listen((server) {
          following?.cancel();
          following = server?.info.stream().listen(listener.add);
          if (server == null) listener.add(null);
        });
    listener.onCancel = () async {
      await sessions.cancel();
      await following?.cancel();
    };
  });

  @override
  Future<void> markAnnouncementRead({
    required String announcementId,
    required int updatedAtMs,
  }) async => phone.ownServer?.markRead(
    (announcement) =>
        announcement.id == announcementId &&
        announcement.updatedAtMs == updatedAtMs,
  );

  @override
  Future<StorageUse> storageUse() async => storage;

  @override
  Future<TaskHandle> clearFiles({
    required List<String> conversationIds,
    required bool pictures,
    required bool files,
  }) async {
    final task = MockTaskHandle();
    clearings.add(task);
    task
        .wait()
        .then(
          (_) => storage = _cleared(
            storage,
            conversationIds.toSet(),
            pictures: pictures,
            files: files,
          ),
        )
        .ignore();
    if (!holdTasks) scheduleMicrotask(task.finish);
    return task;
  }

  static StorageUse _cleared(
    StorageUse storage,
    Set<String> conversationIds, {
    required bool pictures,
    required bool files,
  }) {
    final conversations = [
      for (final conversation in storage.conversations)
        if (!conversationIds.contains(conversation.conversationId))
          conversation
        else
          ConversationStorage(
            conversationId: conversation.conversationId,
            kind: conversation.kind,
            name: conversation.name,
            communityName: conversation.communityName,
            picturesBytes: pictures ? 0 : conversation.picturesBytes,
            filesBytes: files ? 0 : conversation.filesBytes,
          ),
    ];
    return StorageUse(
      messagesBytes: storage.messagesBytes,
      conversations: [
        for (final conversation in conversations)
          if (conversation.picturesBytes + conversation.filesBytes > 0)
            conversation,
      ],
      cacheBytes: storage.cacheBytes,
    );
  }

  @override
  Future<void> clearCache() async => storage = StorageUse(
    messagesBytes: storage.messagesBytes,
    conversations: storage.conversations,
    cacheBytes: 0,
  );
}
