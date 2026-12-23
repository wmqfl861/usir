// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the pages about backup files share.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/backup.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';

import '../../support/taps.dart';

/// The password of the files.
const password = 'correct horse battery';

/// The account of [MockPhone.regular].
const account = '@umockaccountaaaa:usir.test';

/// A backup file of the user, as they would have it on a computer.
MockBackup backupOf(
  String userId, {
  int? key,
  bool keyFile = false,
  int? encryptionIdentity = 1,
  bool damaged = false,
  UsirError? openError,
  TransferReport report = mockTransferReport,
  List<ArchivedConversation>? conversations,
}) => MockBackup(
  userId: userId,
  password: password,
  key: key,
  keyFile: keyFile,
  encryptionIdentity: encryptionIdentity,
  createdAtMs: DateTime(2026, 6, 20, 9, 5).millisecondsSinceEpoch,
  damaged: damaged,
  openError: openError,
  report: report,
  conversations: conversations ?? _conversations,
);

final _conversations = [
  ArchivedConversation(
    conversationId: 'chat-ada',
    kind: ArchivedKind.chat,
    name: 'Ada',
    lastActivityAtMs: DateTime(2026, 6, 20, 8, 58).millisecondsSinceEpoch,
  ),
  ArchivedConversation(
    conversationId: 'channel-general',
    kind: ArchivedKind.channel,
    name: '综合聊天',
    communityName: '读书会',
    lastActivityAtMs: DateTime(2026, 6, 19, 21, 30).millisecondsSinceEpoch,
  ),
  ArchivedConversation(
    conversationId: 'channel-news',
    kind: ArchivedKind.channel,
    name: '群公告',
    communityName: '读书会',
    lastActivityAtMs: DateTime(2026, 5, 2, 12).millisecondsSinceEpoch,
  ),
  const ArchivedConversation(
    conversationId: 'chat-nameless',
    kind: ArchivedKind.chat,
  ),
];

/// Where a file task has come to.
TaskProgress progressOf(int megabytes, {String stage = 'messages'}) =>
    TaskProgress(
      done: BigInt.from(megabytes * 1024 * 1024),
      total: BigInt.from(340 * 1024 * 1024),
      stage: stage,
    );

/// Types [text] as the password of a new file.
Future<void> typeNewPassword(WidgetTester tester, String text) async {
  await typeInto(tester, key('newPassword.typed'), text);
  await typeInto(tester, key('newPassword.again'), text);
}

/// Takes the file that the user kept last, or the one that they choose, and
/// opens it.
Future<void> openFile(WidgetTester tester, {String secret = password}) async {
  await tapOn(tester, key('file.pick'));
  await typeInto(tester, key('file.password'), secret);
  await tapOn(tester, key('file.open'));
}
