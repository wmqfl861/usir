// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/community_admin/file_usage_page.dart';
import 'package:usir_app/features/community_admin/manage_page.dart';

import '../communities/group_files.dart';

const _page = FileUsagePage(communityId: hiking);
const _megabyte = 1024 * 1024;

void main() {
  setUpGoldens();

  /// The names on the page and what stands beside them, from above.
  List<(String, String)> usage(WidgetTester tester) => [
    for (final row in tester.widgetList<ListRow>(find.byType(ListRow)))
      (row.title, (row.trailing! as Text).data!),
  ];

  pageGolden(
    'file_usage',
    core: demoCore,
    page: () => FileUsagePage(communityId: DemoCommunity.hiking.id),
    act: settle,
  );

  pageGolden(
    'file_usage_none',
    core: () => withFiles(const [], role: CommunityRole.owner).core,
    page: () => _page,
    act: settle,
  );

  /// The group files of the member [person] of a demo community.
  void filesPicture(String name, DemoPerson person) => pageGolden(
    name,
    core: demoCore,
    page: () => MemberFilesPage(
      communityId: DemoCommunity.hiking.id,
      handle: demoHandle(person),
      name: person.nickname,
      mine: false,
    ),
    act: settle,
  );

  filesPicture('member_files', DemoPerson.gu);
  filesPicture('member_files_none', DemoPerson.shuqing);

  testWidgets('is for the owner and the admins', (tester) async {
    for (final role in [CommunityRole.owner, CommunityRole.admin]) {
      final now = withFiles(const [], role: role);
      await pumpPage(tester, now.core, const ManagePage(communityId: hiking));
      await tapOn(tester, key('manage.files'));
      expect(find.byType(FileUsagePage), findsOneWidget);
    }
    await pumpPage(
      tester,
      withFiles(const []).core,
      const ManagePage(communityId: hiking),
    );
    expect(key('manage.files'), findsNothing);
  });

  testWidgets('says who takes how much, the most first, and keeps up', (
    tester,
  ) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf', size: 3 * _megabyte, moderator: true),
      ownFile('list', '装备清单.xlsx', size: 2 * _megabyte),
    ], role: CommunityRole.admin);
    now.communities.inside.setOtherFiles('ada', 5 * _megabyte);
    await pumpPage(tester, now.core, _page);
    await settle(tester);
    expect(usage(tester), [('Ada', '5 MB'), ('小本', '3 MB'), ('小满', '2 MB')]);
    expect(find.text('已用 10 MB，共 2 GB'), findsOneWidget);
    // The account tells apart those with the same name.
    expect(find.text('@uben:usir.test', findRichText: true), findsOneWidget);
    // Whose files they are depends on the server of the account.
    expect(find.textContaining('账号在 usir.test 的成员'), findsOneWidget);

    now.files.receive(
      fileOf('more', '照片.zip', size: 30 * _megabyte, moderator: true),
    );
    await settle(tester);
    expect(usage(tester).first, ('小本', '33 MB'));
    now.communities.inside.setOtherFiles('ada', 0);
    await settle(tester);
    expect(usage(tester), [('小本', '33 MB'), ('小满', '2 MB')]);
  });

  testWidgets('leads to the files of one member, to delete some', (
    tester,
  ) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf', size: 3 * _megabyte, moderator: true),
      fileOf(
        'other',
        '集合地点.pdf',
        size: _megabyte,
        sender: ada,
        moderator: true,
      ),
      ownFile('list', '装备清单.xlsx', size: 2 * _megabyte),
      fileOf('deleted', '收款码.pdf', moderator: true),
    ], role: CommunityRole.admin);
    now.files.deleteByOperator('deleted', encrypted: true);
    await pumpPage(tester, now.core, _page);
    await settle(tester);
    await tapOn(tester, key('usage.ben'));
    await settle(tester);
    expect(find.text('小本 的群文件'), findsOneWidget);
    expect(key('file.map'), findsOneWidget);
    // Nor what takes no space any more.
    expect(key('file.other'), findsNothing);
    expect(key('file.deleted'), findsNothing);
    expect(key('file.list'), findsNothing);
    // It is a list to look through, not the place to upload.
    expect(key('files.upload'), findsNothing);

    await tapOn(tester, key('file.map'));
    expect(find.text('小本 的资料'), findsNothing);
    await tapOn(tester, find.text('删除'));
    await tapOn(tester, agree);
    expect(key('file.map'), findsNothing);
    expect(find.text('没有这名成员上传的群文件'), findsOneWidget);
    await goBack(tester);
    await settle(tester);
    expect(usage(tester), [('小满', '2 MB'), ('Ada', '1 MB')]);

    // The user's own ones too.
    await tapOn(tester, key('usage.me'));
    await settle(tester);
    expect(key('file.list'), findsOneWidget);
    expect(key('file.other'), findsNothing);
  });

  testWidgets('explains space that no group file takes', (tester) async {
    final now = withFiles(const [], role: CommunityRole.admin);
    now.communities.inside.setOtherFiles('ben', 5 * _megabyte);
    await pumpPage(tester, now.core, _page);
    await settle(tester);
    await tapOn(tester, key('usage.ben'));
    await settle(tester);
    expect(find.textContaining('聊天频道里的图片、语音和文件'), findsOneWidget);
  });

  testWidgets('says why it does not know, and asks again', (tester) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf', size: _megabyte, moderator: true),
    ], role: CommunityRole.admin);
    now.communities.inside.fileUsageError = offline;
    await pumpPage(tester, now.core, _page);
    await settle(tester);
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    now.communities.inside.fileUsageError = null;
    await tapOn(tester, key('page.retry'));
    expect(usage(tester), [('小本', '1 MB')]);

    // What it knew stays when the next answer does not come.
    now.communities.inside
      ..fileUsageError = offline
      ..setOtherFiles('ada', 5 * _megabyte);
    await settle(tester);
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    expect(usage(tester), [('小本', '1 MB')]);
    now.communities.inside.fileUsageError = null;
    await tapOn(tester, key('usage.retry'));
    expect(find.textContaining('连不上服务器'), findsNothing);
    expect(usage(tester), [('Ada', '5 MB'), ('小本', '1 MB')]);
  });

  testWidgets('ends with the rights of the user', (tester) async {
    final now = withFiles([
      fileOf('map', '北线路线图.pdf', moderator: true),
    ], role: CommunityRole.admin);
    await pumpPage(tester, now.core, _page);
    await settle(tester);
    expect(usage(tester), hasLength(1));
    now.communities.inside.current = communityIn(const CommunityState.member());
    await settle(tester);
    expect(find.text('现在不能查看文件空间'), findsOneWidget);
    expect(find.byType(ListRow), findsNothing);
    now.communities.inside.current = communityIn(
      const CommunityState.removed(byOperator: false),
      wasIn: true,
    );
    await settle(tester);
    expect(find.text('现在不能查看文件空间'), findsNothing);
    expect(find.textContaining('移出'), findsOneWidget);
  });
}
