// SPDX-License-Identifier: AGPL-3.0-only

// The golden images are drawn on Linux, as in CI.
@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/deletion_page.dart';
import 'package:usir_app/features/communities/member_page.dart';
import 'package:usir_app/features/community_admin/file_usage_page.dart';
import 'package:usir_app/features/conversation/image_page.dart';
import 'package:usir_app/features/reports/operator_report_page.dart';
import 'package:usir_app/features/reports/report_page.dart';
import 'package:usir_app/shell/system_services.dart';

import '../conversation/conversations.dart' as talk;
import 'group_files.dart';

void main() {
  setUpGoldens();

  const page = CommunityPage(communityId: hiking, channel: 'files');

  /// The row of the file in the message [id], and the button beside a file.
  Finder row(String id) => key('file.$id');
  Finder button(String name) => key('file.$name');

  /// Opens the group files of [core].
  Future<void> open(WidgetTester tester, MockUsirApp core) async {
    await pumpPage(tester, core, page);
    // The community opens first, then the channel.
    await withClock(Clock.fixed(pictureTime), () => settle(tester));
  }

  /// What the user can do with the file in the message [id].
  Future<List<String>> menuOf(WidgetTester tester, String id) async {
    await tapOn(tester, row(id));
    final entries = [
      for (final tile in tester.widgetList<ListTile>(find.byType(ListTile)))
        (tile.title! as Text).data!,
    ];
    await tester.tapAt(const Offset(10, 10));
    await settle(tester);
    return entries;
  }

  /// A channel with [unread] messages that the user has not seen, where they
  /// cannot upload for the reason [noSend].
  ConversationState channel({int unread = 0, NoSendReason? noSend}) =>
      ConversationState(
        noSend: noSend,
        unread: unread,
        unreadMentions: 0,
        mute: const MuteState(muted: false),
        mayMentionEveryone: false,
        otherAccounts: const [],
      );

  late FilesChannel shown;
  pageGolden(
    'files_states',
    core: () {
      final now = withFiles([
        fileOf(
          'old',
          '第一次活动的签到表.xlsx',
          ago: const Duration(days: 40),
          unproven: UnprovenReason.oldBackup,
        ),
        fileOf(
          'handed',
          '路线讨论.md',
          size: 8_000,
          ago: const Duration(days: 20),
          unproven: UnprovenReason.handedOver,
        ),
        fileOf(
          'gone',
          '去年的照片.zip',
          size: 310_000_000,
          ago: const Duration(days: 9),
          state: const AttachmentState.gone(),
        ),
        fileOf(
          'key',
          null,
          ago: const Duration(days: 3),
          content: const MessageContent.unreadable(
            reason: UnreadableReason.keyMissing,
          ),
        ),
        fileOf(
          'early',
          null,
          ago: const Duration(days: 2, hours: 12),
          content: const MessageContent.unreadable(
            reason: UnreadableReason.notThereYet,
          ),
        ),
        fileOf(
          'unvouched',
          null,
          ago: const Duration(days: 2),
          sender: null,
          content: const MessageContent.unvouched(
            reason: UnvouchedReason.notEncrypted,
          ),
        ),
        fileOf('coming', '下山路线.gpx', size: 640_000),
        fileOf(
          'broken',
          '集合地点.pdf',
          ago: const Duration(minutes: 50),
          state: const AttachmentState.failed(error: offline),
        ),
        ownFile(
          'stays',
          '身份证.jpg',
          ago: const Duration(minutes: 20),
          sending: const SendState.notRecalled(error: talk.unwell),
        ),
        ownFile(
          'failed',
          '保险单.pdf',
          ago: const Duration(minutes: 4),
          sending: const SendState.failed(error: offline),
        ),
        ownFile(
          'going',
          '装备清单 2026 年夏天的最终版（请大家核对）.xlsx',
          ago: const Duration(minutes: 1),
          state: const AttachmentState.transferring(),
          sending: const SendState.sending(),
        ),
      ]);
      shown = now.files;
      return now.core;
    },
    page: () => page,
    size: const Size(360, 1240),
    act: (tester) async {
      await settle(tester);
      await shown.download(messageId: 'coming');
      await settle(tester);
      shown.reportTransfer(
        'coming',
        TaskProgress(
          done: BigInt.from(240_000),
          total: BigInt.from(640_000),
          stage: 'download',
        ),
      );
    },
  );

  // The operator of the server deleted all but one. Those that are encrypted
  // stay on this phone.
  pageGolden(
    'files_deleted',
    core: () {
      final now = withFiles([
        fileOf('map', '北线路线图.pdf', ago: const Duration(days: 2)),
        fileOf('offer', '付款方式.pdf', ago: const Duration(days: 1)),
        ownFile('code', '收款码.pdf', ago: const Duration(hours: 3)),
        ownFile('prices', '装备报价.xlsx'),
      ]);
      now.files
        ..deleteByOperator('offer', encrypted: true)
        ..deleteByOperator('code')
        ..deleteByOperator('prices', encrypted: true);
      return now.core;
    },
    page: () => page,
    act: settle,
  );

  pageGolden(
    'files_menu',
    core: () => withFiles([
      fileOf('photo', null, content: imageOf('山脊上的日落.jpg'), moderator: true),
    ], role: CommunityRole.admin).core,
    page: () => page,
    act: (tester) async {
      await settle(tester);
      await tapOn(tester, row('photo'));
    },
  );

  pageGolden(
    'files_none',
    core: () => withFiles(
      const [],
      route: FileRoute(maxBytes: BigInt.from(100 * 1024 * 1024)),
    ).core,
    page: () => page,
    act: settle,
  );

  pageGolden(
    'files_as_it_is',
    core: () => withFiles(const []).core,
    page: () => page,
    act: (tester) async {
      await settle(tester);
      systemOf(tester).kept['IMG_0141.heic'] = anyFile;
      await tapOn(tester, key('files.upload'));
    },
  );

  /// The group files of a community without space for more.
  void fullPicture(String name, CommunityRole role) => pageGolden(
    name,
    core: () {
      final now = withFiles([
        fileOf('map', '北线路线图.pdf', moderator: role != CommunityRole.member),
      ], role: role);
      now.communities.inside.setOtherFiles('ben', 2 * 1024 * 1024 * 1024);
      return now.core;
    },
    page: () => page,
    act: settle,
  );

  fullPicture('files_full', CommunityRole.member);
  fullPicture('files_full_admin', CommunityRole.admin);

  testWidgets('says of each file how large it is, when it came and from whom', (
    tester,
  ) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf', ago: const Duration(days: 1)),
      ownFile('list', '装备清单.xlsx', size: 48_000),
      fileOf('odd', null, size: null, sender: null),
    ]);
    await open(tester, now.core);
    // The latest first.
    expect(
      tester.getCenter(row('odd')).dy,
      lessThan(tester.getCenter(row('list')).dy),
    );
    expect(
      tester.getCenter(row('list')).dy,
      lessThan(tester.getCenter(row('map')).dy),
    );
    expect(find.text('1.1 MB · 昨天 · 小本'), findsOneWidget);
    expect(find.text('46.9 KB · 12:30 · 我'), findsOneWidget);
    // Without a name, and from somebody whom this phone does not know.
    expect(find.text('没有名字的文件'), findsOneWidget);
    expect(find.text('12:30 · 没有名字的成员'), findsOneWidget);
  });

  testWidgets('follows what comes and goes', (tester) async {
    final now = withFiles(const []);
    await open(tester, now.core);
    expect(find.text('还没有群文件'), findsOneWidget);
    now.files.receive(fileOf('map', '北线路线图.pdf'));
    await settle(tester);
    expect(row('map'), findsOneWidget);
    expect(find.text('还没有群文件'), findsNothing);
    // Nobody writes here, and if somebody does it is not a file.
    now.files.receive(talk.incoming('text', '大家好'));
    await settle(tester);
    expect(find.text('大家好'), findsNothing);
    await tapOn(tester, find.text('北线路线图.pdf'));
    now.files.recallByOther('map');
    await settle(tester);
    expect(find.text('还没有群文件'), findsOneWidget);
    // Its menu is still open.
    await tapOn(tester, find.text('下载'));
    expect(find.text('这个文件已经被删除了'), findsOneWidget);
  });

  testWidgets('downloads a file, says how far it is, and stops', (
    tester,
  ) async {
    final now = withFiles([fileOf('map', '北线路线图.pdf', size: 1024 * 1024)]);
    await open(tester, now.core);
    await tapOn(tester, button('download'));
    expect(button('download'), findsNothing);
    now.files.reportTransfer(
      'map',
      TaskProgress(
        done: BigInt.from(512 * 1024),
        total: BigInt.from(1024 * 1024),
        stage: 'download',
      ),
    );
    await settle(tester);
    expect(find.textContaining('512 KB'), findsOneWidget);
    await tapOn(tester, button('stopDownload'));
    expect(find.textContaining('512 KB'), findsNothing);

    await tapOn(tester, button('download'));
    now.files.finishTransfer('map');
    await settle(tester);
    expect(button('stopDownload'), findsNothing);
    expect(button('open'), findsOneWidget);
  });

  testWidgets('says beside a file why it did not come, and tries again', (
    tester,
  ) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf'),
      fileOf('list', '装备清单.xlsx'),
    ]);
    await open(tester, now.core);
    await tapOn(tester, button('download').last);
    now.files.finishTransfer('map', offline);
    await settle(tester);
    expect(find.textContaining('没有下载成功\n连不上服务器'), findsOneWidget);
    await tapOn(tester, button('download').last);
    expect(find.textContaining('没有下载成功'), findsNothing);
    expect(button('stopDownload'), findsOneWidget);
  });

  testWidgets('opens a file in another app', (tester) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf', state: const AttachmentState.local()),
    ]);
    await open(tester, now.core);
    final system = systemOf(tester);
    await tapOn(tester, button('open'));
    expect(system.openedFiles, ['北线路线图.pdf']);
    // Nothing of it stays in the cache.
    expect(now.files.exported.keys, ['map']);
    expect(system.files, isEmpty);
  });

  testWidgets('keeps a copy of a file outside of the app', (tester) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf', state: const AttachmentState.local()),
    ]);
    await open(tester, now.core);
    final system = systemOf(tester);
    await tapOn(tester, row('map'));
    await tapOn(tester, find.text('另存到手机'));
    expect(system.kept.keys, ['北线路线图.pdf']);
    expect(find.text('已经另存到手机'), findsOneWidget);
    expect(system.openedFiles, isEmpty);
    expect(system.files, isEmpty);
  });

  testWidgets('offers to keep a file that nothing opens', (tester) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf', state: const AttachmentState.local()),
    ]);
    await open(tester, now.core);
    final system = systemOf(tester)..opensFiles = false;
    await tapOn(tester, button('open'));
    expect(find.text('没有能打开它的 App'), findsOneWidget);
    await tapOn(tester, agree);
    expect(system.kept.keys, ['北线路线图.pdf']);
    expect(system.files, isEmpty);
  });

  testWidgets('only keeps what would install an app', (tester) async {
    final now = withFiles([
      fileOf('app', '活动助手.apk', state: const AttachmentState.local()),
    ]);
    await open(tester, now.core);
    expect(button('open'), findsNothing);
    expect(await menuOf(tester, 'app'), isNot(contains('用别的 App 打开')));
    final system = systemOf(tester);
    await tapOn(tester, button('save'));
    expect(system.kept.keys, ['活动助手.apk']);
  });

  testWidgets('keeps no copy when the user closes the dialog', (tester) async {
    final now = withFiles([
      fileOf('app', '活动助手.apk', state: const AttachmentState.local()),
    ]);
    await open(tester, now.core);
    final system = systemOf(tester)..closesDialog = true;
    await tapOn(tester, button('save'));
    expect(system.kept, isEmpty);
    expect(find.text('已经另存到手机'), findsNothing);
    expect(system.files, isEmpty);
    // The file is still there to save.
    expect(button('save'), findsOneWidget);
  });

  testWidgets('says beside a file why it did not leave the app', (
    tester,
  ) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf', state: const AttachmentState.local()),
    ]);
    now.files.exportError = offline;
    await open(tester, now.core);
    await tapOn(tester, button('open'));
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    now.files.exportError = null;
    await tapOn(tester, button('open'));
    expect(find.textContaining('连不上服务器'), findsNothing);
    expect(systemOf(tester).openedFiles, ['北线路线图.pdf']);
  });

  testWidgets('uploads the file that the user picks', (tester) async {
    final now = withFiles([
      for (var number = 0; number < 20; number++)
        fileOf('$number', '$number.pdf', ago: Duration(days: 30 - number)),
    ]);
    await open(tester, now.core);
    final system = systemOf(tester)..kept['下山路线.gpx'] = anyFile;
    await tester.drag(find.byType(CustomScrollView), const Offset(0, -900));
    await settle(tester);
    await tapOn(tester, key('files.upload'));
    // The new one is in sight, on its way.
    expect(find.text('下山路线.gpx'), findsOneWidget);
    expect(button('stopUpload'), findsOneWidget);
    // The core library has the copy now, and removes it.
    expect(system.files, hasLength(1));
    final id = mockItemId(now.files.items.last);
    now.files
      ..finishTransfer(id)
      ..setSending(id, const SendState.sent());
    await settle(tester);
    expect(button('stopUpload'), findsNothing);
    expect(button('open'), findsOneWidget);
  });

  testWidgets('uploads a picture without the place where it was taken', (
    tester,
  ) async {
    final now = withFiles(const []);
    await open(tester, now.core);
    systemOf(tester).kept['山脊上的日落.JPG'] = anyFile;
    await tapOn(tester, key('files.upload'));
    // The core library takes the place out of what it gets as a picture.
    expect(now.files.sent, [
      const NewContent.image(
        path: '/cache/1',
        original: true,
        name: '山脊上的日落.JPG',
      ),
    ]);
    expect(find.text('山脊上的日落.JPG'), findsOneWidget);
  });

  testWidgets('asks before a photo or a video goes with its place', (
    tester,
  ) async {
    final now = withFiles(const []);
    // Something else that only has the name of a picture.
    now.files.readsPictures = false;
    await open(tester, now.core);
    final system = systemOf(tester);
    for (final name in ['IMG_0141.heic', 'clip.MOV', 'scan.jpg']) {
      system.kept[name] = anyFile;
      now.files.sent.clear();
      await tapOn(tester, key('files.upload'));
      expect(find.text('原样上传“$name”？'), findsOneWidget);
      await tapOn(tester, refuse);
      expect(now.files.sent, isEmpty);
      expect(find.text(name), findsNothing);
      expect(system.files.values.where((file) => file == anyFile), isEmpty);

      await tapOn(tester, key('files.upload'));
      await tapOn(tester, agree);
      expect(now.files.sent.single, isA<NewContent_File>());
      expect(find.text(name), findsOneWidget);
      system.files.clear();
    }
  });

  testWidgets('uploads nothing when the user closes the dialog', (
    tester,
  ) async {
    final now = withFiles(const []);
    await open(tester, now.core);
    await tapOn(tester, key('files.upload'));
    expect(now.files.items, isEmpty);
    expect(systemOf(tester).files, isEmpty);
    expect(canTap(tester, key('files.upload')), isTrue);
  });

  testWidgets('takes no file that is larger than the server takes', (
    tester,
  ) async {
    final now = withFiles(
      const [],
      route: FileRoute(maxBytes: BigInt.from(100 * 1024 * 1024)),
    );
    await open(tester, now.core);
    expect(find.text('每个文件最大 100 MB'), findsOneWidget);
    systemOf(tester)
      ..kept['去年的照片.zip'] = anyFile
      ..sizes['去年的照片.zip'] = 100 * 1024 * 1024 + 1;
    await tapOn(tester, key('files.upload'));
    expect(find.text('文件太大了，最大只能 100 MB。'), findsOneWidget);
    expect(now.files.items, isEmpty);
    // The next one goes.
    systemOf(tester).sizes.clear();
    await tapOn(tester, key('files.upload'));
    expect(find.textContaining('文件太大了'), findsNothing);
    expect(find.text('去年的照片.zip'), findsOneWidget);
  });

  testWidgets('uploads when nobody knows the limit, and asks again', (
    tester,
  ) async {
    final now = withFiles(
      const [],
      route: FileRoute(maxBytes: BigInt.from(1000)),
    );
    now.files.fetch = () async => throw offline;
    await open(tester, now.core);
    expect(find.textContaining('每个文件最大'), findsNothing);
    systemOf(tester)
      ..kept['去年的照片.zip'] = anyFile
      ..sizes['去年的照片.zip'] = 1001;
    now.files.fetch = null;
    await tapOn(tester, key('files.upload'));
    expect(find.textContaining('文件太大了'), findsOneWidget);
    expect(find.text('每个文件最大 1000 B'), findsOneWidget);
  });

  testWidgets('says why an upload did not start, and removes the copy', (
    tester,
  ) async {
    final now = withFiles(const []);
    await open(tester, now.core);
    final system = systemOf(tester)..kept['下山路线.gpx'] = anyFile;
    now.files.refusal = MockCommunityErrors.noFileSpace(
      scope: 'community',
      limitBytes: 2 * 1024 * 1024 * 1024,
      usedBytes: 2 * 1024 * 1024 * 1024,
    );
    await tapOn(tester, key('files.upload'));
    expect(find.textContaining('社群的文件空间（2 GB）用完了'), findsOneWidget);
    expect(system.files, isEmpty);
    // A file that the phone cannot read, such as one in the cloud.
    system.fileError = const UsirError(
      kind: ErrorKind.invalidInput,
      code: SystemErrorCodes.fileUnreadable,
      message: 'mock error for tests',
    );
    await tapOn(tester, key('files.upload'));
    expect(find.textContaining('读不了这个文件'), findsOneWidget);
    expect(find.textContaining('用完了'), findsNothing);
  });

  testWidgets('stops an upload, starts it again, and gives it up', (
    tester,
  ) async {
    final now = withFiles([
      ownFile(
        'failed',
        '保险单.pdf',
        sending: const SendState.failed(error: offline),
      ),
    ]);
    await open(tester, now.core);
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    expect(await menuOf(tester, 'failed'), ['重试', '不传了']);
    await tapOn(tester, button('uploadAgain'));
    expect(find.textContaining('连不上服务器'), findsNothing);
    expect(await menuOf(tester, 'failed'), ['停止上传']);
    now.files.setSending('failed', const SendState.failed(error: offline));
    await settle(tester);
    await tapOn(tester, row('failed'));
    await tapOn(tester, find.text('不传了'));
    expect(row('failed'), findsNothing);

    systemOf(tester).kept['下山路线.gpx'] = anyFile;
    await tapOn(tester, key('files.upload'));
    expect(find.text('下山路线.gpx'), findsOneWidget);
    await tapOn(tester, button('stopUpload'));
    // Nobody had it yet: nothing to ask.
    expect(find.text('下山路线.gpx'), findsNothing);
    expect(now.files.items, isEmpty);
  });

  testWidgets('asks before it deletes a file that may be there', (
    tester,
  ) async {
    final now = withFiles([
      ownFile(
        'unsure',
        '保险单.pdf',
        sending: const SendState.failed(error: talk.unsure),
      ),
    ]);
    await open(tester, now.core);
    expect(find.textContaining('消息可能已经在频道里了'), findsOneWidget);
    expect(await menuOf(tester, 'unsure'), ['再发一次', '删除']);
    await tapOn(tester, row('unsure'));
    await tapOn(tester, find.text('删除'));
    expect(find.text('删除“保险单.pdf”？'), findsOneWidget);
    await tapOn(tester, key('dialog.confirm'));
    expect(row('unsure'), findsNothing);
  });

  testWidgets('says that a file is still there, and deletes it again', (
    tester,
  ) async {
    const sending = SendState.notRecalled(error: talk.unwell);
    final now = withFiles([ownFile('stays', '身份证.jpg', sending: sending)]);
    await open(tester, now.core);
    expect(find.textContaining('没有删掉，大家还看得到。服务器'), findsOneWidget);
    // Once is enough to offer it.
    expect(await menuOf(tester, 'stays'), isNot(contains('删除')));
    // The user was sure before.
    await tapOn(tester, button('deleteAgain'));
    expect(row('stays'), findsNothing);

    // Whoever cannot write there any more cannot delete anything there.
    now.files.receive(
      ownFile('muted', '身份证.jpg', sending: sending).copy(actions: const []),
    );
    await settle(tester);
    expect(row('muted'), findsOneWidget);
    expect(button('deleteAgain'), findsNothing);
  });

  testWidgets('says when an upload is not on this phone', (tester) async {
    const sending = SendState.failed(error: MockErrors.notFound);
    final now = withFiles([ownFile('failed', '保险单.pdf', sending: sending)]);
    await open(tester, now.core);
    expect(find.textContaining('它的文件不在这台手机上，所以发不出去。'), findsOneWidget);
  });

  testWidgets('says beside an upload whose space is used up', (tester) async {
    final now = withFiles([
      for (final (index, scope) in ['community', 'member', 'account'].indexed)
        ownFile(
          scope,
          '$index.pdf',
          sending: SendState.failed(
            error: MockCommunityErrors.noFileSpace(
              scope: scope,
              limitBytes: 500 * 1024 * 1024,
              usedBytes: 500 * 1024 * 1024,
            ),
          ),
        ),
    ]);
    await open(tester, now.core);
    for (final (scope, whose) in [
      ('community', '社群'),
      ('member', '你在这个社群里'),
      ('account', '你的账号'),
    ]) {
      expect(
        find.descendant(
          of: row(scope),
          matching: find.textContaining('$whose的文件空间（500 MB）用完了'),
        ),
        findsOneWidget,
        reason: scope,
      );
    }
  });

  testWidgets('deletes files of others for the owner and the admins', (
    tester,
  ) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf', moderator: true),
      fileOf('list', '装备清单.xlsx', moderator: true),
    ], role: CommunityRole.admin);
    await open(tester, now.core);
    await tapOn(tester, row('map'));
    await tapOn(tester, find.text('删除'));
    expect(find.text('删除“北线路线图.pdf”？'), findsOneWidget);
    await tapOn(tester, refuse);
    expect(row('map'), findsOneWidget);

    now.files.fetch = () async => throw offline;
    await tapOn(tester, row('map'));
    await tapOn(tester, find.text('删除'));
    await tapOn(tester, agree);
    expect(row('map'), findsOneWidget);
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    expect(find.text('已经删除'), findsNothing);

    now.files.fetch = null;
    await tapOn(tester, row('map'));
    await tapOn(tester, find.text('删除'));
    await tapOn(tester, agree);
    expect(row('map'), findsNothing);
    expect(row('list'), findsOneWidget);
    expect(find.text('已经删除'), findsOneWidget);
  });

  testWidgets('lets ordinary members delete only their own', (tester) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf'),
      ownFile('list', '装备清单.xlsx'),
    ]);
    await open(tester, now.core);
    expect(await menuOf(tester, 'map'), ['下载', '转发', '小本 的资料', '举报']);
    expect(await menuOf(tester, 'list'), ['用别的 App 打开', '另存到手机', '转发', '删除']);
    await tapOn(tester, row('list'));
    await tapOn(tester, find.text('删除'));
    await tapOn(tester, agree);
    expect(row('list'), findsNothing);
    expect(find.text('已经删除'), findsOneWidget);
  });

  testWidgets('names a file in full before the user does something with it', (
    tester,
  ) async {
    const name = '周末爬山 2026 年下半年的路线、集合地点和备用的下山路线，还有每个人要带的东西（讨论稿）.docx';
    final now = withFiles([
      fileOf('plan', name, moderator: true),
    ], role: CommunityRole.owner);
    tester.view.physicalSize = const Size(1080, 2400);
    addTearDown(tester.view.reset);
    await open(tester, now.core);
    // Too long for the list, where the ending stays.
    expect(find.text(name), findsNothing);
    expect(find.textContaining('.docx'), findsOneWidget);
    await tapOn(tester, row('plan'));
    expect(find.textContaining(name), findsOneWidget);
    expect(find.textContaining('小本 上传于 2026年7月1日 12:30'), findsOneWidget);
    await tapOn(tester, find.text('删除'));
    expect(find.textContaining('讨论稿）.docx”？'), findsOneWidget);
  });

  testWidgets('shows an image large', (tester) async {
    final now = withFiles([
      fileOf('photo', null, content: imageOf('山脊上的日落.jpg')),
    ]);
    now.files.mediaBytes['photo'] = talk.demoPicture;
    await open(tester, now.core);
    await tapOn(tester, row('photo'));
    await tapOn(tester, find.text('看图片'));
    expect(find.byType(MessageImagePage), findsOneWidget);
    // It goes away with its file.
    now.files.recallByOther('photo');
    await settle(tester);
    expect(tester.takeException(), isNull);
  });

  testWidgets('sends a file on, also within the same community', (
    tester,
  ) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf', state: const AttachmentState.local()),
    ]);
    await open(tester, now.core);
    await tapOn(tester, row('map'));
    await tapOn(tester, find.text('转发'));
    await tapOn(tester, key('forward.community.$hiking'));
    await tapOn(tester, key('forward.channel.general'));
    expect(find.text('北线路线图.pdf'), findsOneWidget);
    await tapOn(tester, key('forward.send'));
    expect(now.files.forwarded, [
      (
        messageId: 'map',
        to: const ForwardTarget.channel(communityId: hiking, key: 'general'),
      ),
    ]);
    expect(row('map'), findsOneWidget);
  });

  testWidgets('leads to who uploaded a file', (tester) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf'),
      fileOf('note', '说明.txt', sender: null),
    ]);
    await open(tester, now.core);
    expect(await menuOf(tester, 'note'), ['下载', '转发', '举报']);
    await tapOn(tester, row('map'));
    await tapOn(tester, find.text('小本 的资料'));
    expect(find.byType(MemberPage), findsOneWidget);
  });

  testWidgets('leads to a report about a file', (tester) async {
    final now = withFiles([fileOf('map', '北线路线图.pdf')]);
    await open(tester, now.core);
    await tapOn(tester, row('map'));
    await tapOn(tester, find.text('举报'));
    final report = tester.widget<ReportPage>(find.byType(ReportPage));
    expect(
      report.subject.target,
      const ReportTarget.message(
        message: ChannelMessage(channel: 'files', messageId: 'map'),
      ),
    );
    expect(find.text('举报这个文件'), findsOneWidget);
  });

  testWidgets('says what the operator deleted, and leads to why', (
    tester,
  ) async {
    final now = withFiles([
      fileOf('theirs', '付款方式.pdf'),
      fileOf('offer', '低价装备.pdf'),
      ownFile('code', '收款码.pdf'),
      ownFile('prices', '装备报价.xlsx'),
    ]);
    now.files
      ..deleteByOperator('theirs')
      ..deleteByOperator('offer', encrypted: true)
      ..deleteByOperator('code', reason: ReportReason.scam)
      ..deleteByOperator('prices', encrypted: true, reason: ReportReason.spam);
    await open(tester, now.core);
    // Only whoever uploaded a file that is gone hears of it.
    expect(row('theirs'), findsNothing);
    expect(find.text('服务器的运营者删除了你的一个文件'), findsOneWidget);
    expect(find.text('服务器的运营者已经把它从服务器上删除了'), findsNWidgets(2));
    // The server has it no more, and it was not on this phone.
    expect(await menuOf(tester, 'offer'), ['小本 的资料', '举报']);
    expect(await menuOf(tester, 'code'), ['看为什么']);
    expect(await menuOf(tester, 'prices'), [
      '用别的 App 打开',
      '另存到手机',
      '转发',
      '看为什么',
      '删除',
    ]);
    for (final (id, reason) in [('code', '诈骗'), ('prices', '垃圾广告、刷屏')]) {
      await tapOn(tester, row(id));
      await tapOn(tester, find.text('看为什么'));
      expect(find.byType(DeletionPage), findsOneWidget);
      expect(find.text(reason), findsOneWidget);
      await goBack(tester);
    }
  });

  testWidgets('opens nothing that nobody vouches for', (tester) async {
    final now = withFiles([
      fileOf(
        'open',
        null,
        content: const MessageContent.unvouched(
          reason: UnvouchedReason.notEncrypted,
        ),
      ),
      fileOf(
        'device',
        null,
        content: const MessageContent.unvouched(
          reason: UnvouchedReason.unknownDevice,
        ),
      ),
      fileOf(
        'broken',
        null,
        content: const MessageContent.unreadable(
          reason: UnreadableReason.damaged,
        ),
        moderator: true,
      ),
    ], role: CommunityRole.admin);
    await open(tester, now.core);
    expect(find.textContaining('没有加密，不能确定是谁上传的'), findsOneWidget);
    expect(find.textContaining('没有经过核实的设备'), findsOneWidget);
    expect(find.textContaining('信息损坏了'), findsOneWidget);
    // Who it says it is from does not count either.
    expect(find.text('12:30'), findsNWidgets(2));
    expect(button('download'), findsNothing);
    expect(await menuOf(tester, 'open'), ['举报']);
    expect(await menuOf(tester, 'broken'), ['小本 的资料', '举报', '删除']);
  });

  testWidgets('draws a line before what was handed over', (tester) async {
    final now = withFiles([
      fileOf('a', 'a.pdf', unproven: UnprovenReason.handedOver),
      fileOf('b', 'b.pdf', unproven: UnprovenReason.handedOver),
      fileOf('c', 'c.pdf'),
    ]);
    await open(tester, now.core);
    final line = find.textContaining('在这台手机来到这里之前就有了');
    expect(line, findsOneWidget);
    final at = tester.getCenter(line).dy;
    expect(tester.getCenter(row('c')).dy, lessThan(at));
    expect(tester.getCenter(row('b')).dy, greaterThan(at));
  });

  testWidgets('says where the files begin again that it can check', (
    tester,
  ) async {
    final now = withFiles([
      // From a backup.
      fileOf('a', 'a.pdf'),
      fileOf('b', 'b.pdf', unproven: UnprovenReason.handedOver),
      fileOf('c', 'c.pdf'),
    ]);
    await open(tester, now.core);
    final before = tester.getCenter(find.textContaining('来到这里之前就有了')).dy;
    final after = tester.getCenter(find.textContaining('又能核实是谁上传的了')).dy;
    final [a, b, c] = [
      for (final id in ['a', 'b', 'c']) tester.getCenter(row(id)).dy,
    ];
    expect([
      c,
      before,
      b,
      after,
      a,
    ], orderedEquals([c, before, b, after, a]..sort()));
  });

  testWidgets('says that older files are on their way, or did not come', (
    tester,
  ) async {
    final now = withFiles(const []);
    now.communities.inside.olderFiles = const OlderFiles.loading();
    await open(tester, now.core);
    // Not that there are none.
    expect(find.text('还没有群文件'), findsNothing);
    now.communities.inside.olderFiles = const OlderFiles.failed(error: offline);
    await settle(tester);
    expect(find.text('还没有群文件'), findsNothing);
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    await tapOn(tester, key('page.retry'));

    now.files.receive(fileOf('map', '北线路线图.pdf'));
    await settle(tester);
    Finder line(String text) => find.textContaining(text, findRichText: true);
    expect(line('没有取到更早的文件，点这里再试'), findsOneWidget);
    await tapOn(tester, key('files.older'));
    // Those that are here stay meanwhile.
    expect(row('map'), findsOneWidget);
    now.communities.inside.olderFiles = const OlderFiles.loading();
    await settle(tester);
    expect(line('正在取更早的文件'), findsOneWidget);
    now.communities.inside.olderFiles = const OlderFiles.complete();
    await settle(tester);
    expect(line('更早的文件'), findsNothing);
    expect(row('map'), findsOneWidget);
  });

  testWidgets('says what is not here where nobody is logged in any more', (
    tester,
  ) async {
    void moveOn(MockUsirApp core) => core.phone.session.value =
        const SessionState(phase: SessionPhase.readOnly, userId: me);
    const elsewhere = OlderFiles.failed(error: MockErrors.noSession);
    final now = withFiles([
      fileOf('map', '北线路线图.pdf'),
      fileOf(
        'photo',
        null,
        content: imageOf('合影.jpg', state: const AttachmentState.remote()),
      ),
      fileOf('list', '装备清单.xlsx', state: const AttachmentState.local()),
    ]);
    now.communities.inside.olderFiles = elsewhere;
    moveOn(now.core);
    await open(tester, now.core);
    expect(find.text('这台手机上没有这个文件'), findsOneWidget);
    expect(find.text('这台手机上没有这张图片'), findsOneWidget);
    expect(button('download'), findsNothing);
    expect(button('open'), findsOneWidget);
    final offers = await menuOf(tester, 'photo');
    expect(offers, isNot(anyOf(contains('下载'), contains('看图片'))));
    expect(find.text('更早的文件不在这台手机上'), findsOneWidget);
    expect(key('files.older'), findsNothing);

    final none = withFiles(const []);
    none.communities.inside.olderFiles = elsewhere;
    moveOn(none.core);
    await open(tester, none.core);
    expect(find.text('这台手机上没有群文件'), findsOneWidget);
    expect(key('page.retry'), findsNothing);
    // Something else is wrong.
    none.communities.inside.olderFiles = const OlderFiles.failed(
      error: MockErrors.archiveBusy,
    );
    await settle(tester);
    expect(find.text('这台手机上没有群文件'), findsNothing);
    expect(key('page.retry'), findsOneWidget);
  });

  testWidgets('says who can upload when the user cannot', (tester) async {
    for (final (reason, text) in [
      (const NoSendReason.adminsOnly(), '只有群主和管理员可以上传群文件'),
      (const NoSendReason.mutedAll(), '已经全员禁言，只有群主和管理员可以上传'),
      (
        NoSendReason.muted(untilMs: before(-const Duration(days: 1))),
        '你被禁言了，2026年7月2日 14:30 之后可以上传',
      ),
      (
        NoSendReason.communityClosing(dissolvesAtMs: dissolution),
        '社群正在关闭，不能再上传群文件',
      ),
    ]) {
      final now = withFiles([
        fileOf('map', '北线路线图.pdf'),
      ], channel: closed(reason));
      await open(tester, now.core);
      expect(find.text(text), findsOneWidget);
      expect(key('files.upload'), findsNothing);
      // Fetching them is for everyone.
      expect(button('download'), findsOneWidget);
    }
  });

  testWidgets('explains the space for files, and warns when it runs out', (
    tester,
  ) async {
    final now = withFiles([fileOf('map', '北线路线图.pdf', size: 1024 * 1024)]);
    now.communities.inside
      ..fileSpaceLimit = 1024 * 1024 * 1024
      ..setOtherFiles('ada', 255 * 1024 * 1024);
    await open(tester, now.core);
    expect(find.text('已用 256 MB，共 1 GB'), findsOneWidget);
    await tapOn(tester, key('files.space'));
    expect(find.textContaining('账号在 usir.test 的成员'), findsOneWidget);
    expect(find.textContaining('一共可以占 1 GB'), findsOneWidget);
    await tapOn(tester, key('dialog.ok'));

    now.communities.inside.setOtherFiles('ada', 1023 * 1024 * 1024);
    await settle(tester);
    expect(find.textContaining('文件空间用完了，现在不能上传'), findsOneWidget);
    expect(key('files.upload'), findsNothing);
    // Somebody deleted some.
    now.communities.inside.setOtherFiles('ada', 0);
    await settle(tester);
    expect(key('files.upload'), findsOneWidget);
    // The operator gives none at all.
    now.communities.inside.fileSpaceLimit = 0;
    await settle(tester);
    expect(key('files.upload'), findsNothing);
    // Nobody knows: then the server says so.
    now.communities.inside.fileSpaceLimit = null;
    await settle(tester);
    expect(key('files.space'), findsNothing);
    expect(key('files.upload'), findsOneWidget);
  });

  testWidgets('leads the owner and the admins to who takes the space', (
    tester,
  ) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf', moderator: true),
    ], role: CommunityRole.admin);
    await open(tester, now.core);
    await tapOn(tester, key('files.space'));
    expect(find.byType(FileUsagePage), findsOneWidget);
    await goBack(tester);
    now.communities.inside.setOtherFiles('ben', 2 * 1024 * 1024 * 1024);
    await settle(tester);
    expect(find.textContaining('现在谁也不能上传'), findsOneWidget);
    await tapOn(tester, key('files.usage'));
    expect(find.byType(FileUsagePage), findsOneWidget);
  });

  testWidgets('counts the files as read once the user sees them', (
    tester,
  ) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf'),
      fileOf('list', '装备清单.xlsx'),
    ], channel: channel(unread: 2));
    await open(tester, now.core);
    expect(now.files.current.unread, 0);

    // Not while the user is somewhere else.
    leaveApp(tester);
    now.files.receive(fileOf('new', '下山路线.gpx'));
    await settle(tester);
    expect(now.files.current.unread, 1);
    await comeBack(tester);
    expect(now.files.current.unread, 0);

    // What is no file counts as well, and so does what somebody took back.
    now.files.receive(talk.incoming('text', '大家好'));
    await settle(tester);
    expect(now.files.current.unread, 0);
  });

  testWidgets('keeps the files of a community that the user left', (
    tester,
  ) async {
    final now = withFiles(
      [fileOf('map', '北线路线图.pdf', state: const AttachmentState.local())],
      state: const CommunityState.left(),
      access: const ChannelAccess.notJoined(),
      channel: closed(const NoSendReason.notInChannel()),
    );
    await open(tester, now.core);
    await tapOn(tester, key('outside.kept'));
    await settle(tester);
    await tapOn(tester, key('channel.files'));
    await settle(tester);
    expect(row('map'), findsOneWidget);
    expect(key('files.upload'), findsNothing);
    // The space is no longer theirs.
    expect(key('files.space'), findsNothing);
    await tapOn(tester, row('map'));
    await tapOn(tester, find.text('另存到手机'));
    expect(systemOf(tester).kept.keys, ['北线路线图.pdf']);
    // Its owner and admins do not hear of it from outside.
    await tapOn(tester, row('map'));
    await tapOn(tester, find.text('举报'));
    final report = tester.widget<OperatorReportPage>(
      find.byType(OperatorReportPage),
    );
    expect(report.messages, const [(channel: 'files', messageId: 'map')]);
  });

  testWidgets('says why the files do not open, and tries again', (
    tester,
  ) async {
    final now = withFiles([fileOf('map', '北线路线图.pdf')]);
    now.communities.openError = offline;
    await open(tester, now.core);
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    now.communities.openError = null;
    await tapOn(tester, key('page.retry'));
    await settle(tester);
    expect(row('map'), findsOneWidget);
  });
}
