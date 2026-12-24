// SPDX-License-Identifier: AGPL-3.0-only

// Reading a backup file without importing it, and exporting it once more.

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/backup.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/backup/archive_page.dart';
import 'package:usir_app/features/backup/backup_file_page.dart';
import 'package:usir_app/features/backup/export_backup_page.dart';
import 'package:usir_app/features/conversation/conversation_view.dart';
import 'package:usir_app/features/conversation/input_bar.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../me/pages.dart';
import 'pages.dart';

/// The conversations cannot be read until the test says otherwise.
class _Busy with MockOpaque implements ReadOnlyArchive {
  bool isBusy = true;

  @override
  BackupInfo info() => const BackupInfo(
    userId: account,
    createdAtMs: 0,
    keyFile: false,
    origin: BackupOrigin.unknown,
    canLogIn: false,
  );

  @override
  MissingParts missing() =>
      const MissingParts(damaged: false, leftOut: 0, needsUpdate: false);

  @override
  Future<List<ArchivedConversation>> conversations() async =>
      isBusy ? throw MockErrors.archiveBusy : const [];

  @override
  Future<Conversation> openConversation({required String conversationId}) =>
      throw MockErrors.notFound;

  @override
  Future<TransferTask> exportAgain({
    required String path,
    required String password,
  }) => throw MockErrors.notFound;
}

/// Opens [file] to read it, on a phone without an account.
Future<MockReadOnlyArchive> _read(WidgetTester tester) async {
  systemOf(tester).kept['backup.usir'] = backupOf(
    account,
    report: const TransferReport(
      conversations: 3,
      messages: 4821,
      messageKeys: 0,
      files: 0,
      leftOut: 3,
      needsUpdate: false,
      unsent: 0,
      noMessageKeys: false,
    ),
  );
  await openFile(tester);
  await tapOn(tester, key('backup.read'));
  final page = tester.widget<ArchivePage>(find.byType(ArchivePage));
  return page.archive as MockReadOnlyArchive;
}

const _ada = MessageSender(
  memberId: 'ada',
  name: 'Ada',
  role: CommunityRole.owner,
);
const _ben = MessageSender(
  memberId: 'ben',
  name: '小本',
  role: CommunityRole.member,
);

MessageView _message(
  String id,
  String text,
  DateTime sentAt, {
  MessageSender sender = _ada,
}) => MessageView(
  messageId: id,
  sender: sender,
  outgoing: false,
  sentAtMs: sentAt.millisecondsSinceEpoch,
  content: MessageContent.text(text: text, mentions: const []),
  mentionsMe: false,
  actions: const [],
);

/// Opens the channel, and has something said there.
Future<MockConversation> _openChannel(
  WidgetTester tester,
  MockReadOnlyArchive archive,
) async {
  await tapOn(tester, key('archive.channel-general'));
  final channel = archive.opened['channel-general']!
    ..receive(_message('1', '这个月读《边城》，周五晚上聊。', DateTime(2026, 6, 19, 21, 12)))
    ..receive(
      _message('2', '好的，我带书来', DateTime(2026, 6, 19, 21, 30), sender: _ben),
    );
  await settle(tester);
  return channel;
}

void main() {
  setUpGoldens();

  pageGolden('archive', page: () => const OpenBackupPage(), act: _read);

  pageGolden(
    'archive_channel',
    page: () => const OpenBackupPage(),
    act: (tester) async => _openChannel(tester, await _read(tester)),
  );

  pageGolden(
    'archive_export',
    size: Size(phone.width, 900),
    page: () => const OpenBackupPage(),
    act: (tester) async {
      await _read(tester);
      await tapOn(tester, key('archive.export'));
    },
  );

  pageGolden(
    'archive_export_done',
    page: () => const OpenBackupPage(),
    act: (tester) async {
      await _read(tester);
      await tapOn(tester, key('archive.export'));
      await typeNewPassword(tester, password);
      await tapOn(tester, key('export.go'));
      await tapOn(tester, key('export.keep'));
    },
  );

  testWidgets('shows what is in the file, and what that is worth', (
    tester,
  ) async {
    await showOn(tester, MockPhone(), const OpenBackupPage());
    final archive = await _read(tester);
    expect(find.text('Ada'), findsOneWidget);
    expect(find.text('综合聊天'), findsOneWidget);
    expect(find.text('读书会'), findsNWidgets(2));
    expect(find.text('没有名字'), findsOneWidget);
    // Nothing on it is a secret.
    expect(systemOf(tester).screenHidden, isFalse);

    // Every page says that it is an archive.
    final banner = find.text('存档：2026年6月20日 09:05 导出，账号 $account');
    expect(banner, findsOneWidget);
    await tapOn(tester, key('archive.banner'));
    expect(find.textContaining('证明不了消息真的是谁发的'), findsOneWidget);
    await tapOn(tester, key('dialog.ok'));

    final channel = await _openChannel(tester, archive);
    expect(banner, findsOneWidget);
    expect(find.textContaining('这个月读《边城》'), findsOneWidget);
    expect(find.text('小本'), findsOneWidget);
    // There is nowhere to write.
    expect(find.byType(InputBar), findsNothing);

    await goBack(tester);
    expect(channel.isDisposed, isTrue);
    await tapOn(tester, key('archive.chat-ada'));
    expect(
      tester
          .widget<ConversationView>(find.byType(ConversationView))
          .showsSenders,
      isFalse,
    );
    expect(archive.opened.keys, ['channel-general', 'chat-ada']);
    await goBack(tester);
    await goBack(tester);
    expect(find.byType(BackupFilePage), findsOneWidget);
  });

  testWidgets('can be exported again, for reading only', (tester) async {
    final core = await showOn(
      tester,
      MockPhone.keyIdentity(),
      const OpenBackupPage(),
    );
    final system = systemOf(tester);
    await _read(tester);
    await tapOn(tester, key('archive.export'));
    expect(find.text('原来的文件不要删'), findsOneWidget);
    // Somebody else's file has nothing to do with the account.
    expect(find.textContaining('登录你的账号'), findsNothing);
    expect(find.textContaining('更换密钥'), findsNothing);
    await typeNewPassword(tester, 'another long password');
    await tapOn(tester, key('export.go'));
    expect(system.ownerReasons, isEmpty);
    await withClock(
      Clock.fixed(pictureTime),
      () => tapOn(tester, key('export.keep')),
    );
    // The name tells it from the original, and the day is that of the
    // messages.
    final copy = system.kept['U社存档 2026-06-20.usir']!;
    expect(copy.password, 'another long password');
    expect((copy.key, copy.encryptionIdentity), (null, null));
    expect(find.textContaining('里面有 4821 条消息'), findsOneWidget);
    expect(find.textContaining('有 3 条读不出来'), findsOneWidget);
    expect(find.text('原来的文件不要删'), findsOneWidget);
    await tapOn(tester, key('export.done'));
    expect(find.byType(ExportBackupPage), findsNothing);
    expect(core.backupApi.transfers, hasLength(1));
  });

  testWidgets('is stopped or fails while it opens', (tester) async {
    final core = await showOn(tester, MockPhone(), const OpenBackupPage());
    core.backupApi.holdTasks = true;
    systemOf(tester).kept['backup.usir'] = backupOf(account);
    await openFile(tester);
    await tapOn(tester, key('backup.read'));
    final first = core.backupApi.readings.single..report(progressOf(20));
    await settle(tester);
    expect(find.text('正在打开'), findsOneWidget);
    await tapOn(tester, key('transfer.stop'));
    expect(first.cancelRequested, isTrue);
    first.finish(MockErrors.cancelled);
    await settle(tester);
    expect(find.byType(ArchivePage), findsNothing);
    // That is about an import.
    expect(find.textContaining('已经导入的'), findsNothing);

    await tapOn(tester, key('backup.read'));
    core.backupApi.readings.last.finish(MockBackupErrors.damaged);
    await settle(tester);
    expect(find.textContaining('文件坏了或者不完整'), findsOneWidget);

    await tapOn(tester, key('backup.read'));
    core.backupApi.readings.last.finish();
    await settle(tester);
    expect(find.byType(ArchivePage), findsOneWidget);
  });

  testWidgets('says when there is nothing, or it cannot be read', (
    tester,
  ) async {
    final archive = _Busy();
    await showCore(tester, MockUsirApp(), ArchivePage(archive: archive));
    expect(find.text('重试'), findsOneWidget);
    archive.isBusy = false;
    await tapOn(tester, find.text('重试'));
    expect(find.text('里面没有聊天记录'), findsOneWidget);
  });

  testWidgets('says what of the file is not there', (tester) async {
    await showOn(tester, MockPhone(), const OpenBackupPage());
    await _read(tester);
    expect(find.text('有 3 条读不出来，这里没有。'), findsOneWidget);
    expect(find.textContaining('文件坏了'), findsNothing);
    expect(find.textContaining('更新 App'), findsNothing);
    await goBack(tester);
    await goBack(tester);

    // Nothing of it comes before the damage.
    systemOf(tester).kept['backup.usir'] = backupOf(
      account,
      damaged: true,
      report: const TransferReport(
        conversations: 0,
        messages: 0,
        messageKeys: 0,
        files: 0,
        leftOut: 0,
        needsUpdate: true,
        unsent: 0,
        noMessageKeys: false,
      ),
      conversations: const [],
    );
    await openFile(tester);
    await tapOn(tester, key('backup.read'));
    expect(find.text('文件坏了：坏掉的地方往后的都看不到。'), findsOneWidget);
    expect(find.text('更新 App 以后，把这个文件再打开一次。'), findsOneWidget);
    expect(find.textContaining('读不出来'), findsNothing);
    expect(find.text('里面没有聊天记录'), findsOneWidget);
  });

  testWidgets('goes when the file does', (tester) async {
    await showOn(tester, MockPhone(), const OpenBackupPage());
    final archive = await _read(tester);
    await goBack(tester);
    await goBack(tester);
    await settle(tester);
    expect(archive.isDisposed, isTrue);
  });
}
