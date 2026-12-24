// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_account.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/announcements_page.dart';

import '../../support/opened_page.dart';
import '../../support/page_goldens.dart';

void main() {
  setUpGoldens();

  pageGolden(
    'announcements',
    page: () => AnnouncementsPage(announcements: demoAnnouncements()),
  );

  pageGolden(
    'announcements_none',
    page: () => const AnnouncementsPage(announcements: []),
  );

  Announcement written(String? title, String body) => Announcement(
    id: 'a',
    title: title,
    body: body,
    language: 'zh',
    updatedAtMs: 0,
    unread: true,
  );

  testWidgets('says first what no operator needs, however long they are', (
    tester,
  ) async {
    final long = written('升级', '请到 https://usir.example.net 填 12 个词。\n' * 200);
    await pumpPage(
      tester,
      MockUsirApp(),
      AnnouncementsPage(announcements: [long]),
    );
    final needs = find.textContaining('用不着你的 12 个词、密钥文件、口令和验证码');
    expect(needs.hitTestable(), findsOneWidget);
    final card = find.byType(AnnouncementCard);
    expect(find.descendant(of: card, matching: needs), findsNothing);
    expect(
      tester.getBottomLeft(needs).dy,
      lessThan(tester.getTopLeft(card).dy),
    );
  });

  test('without a title the first line stands for it', () {
    expect(announcementTitle(written('维护', '今晚停机。')), '维护');
    expect(announcementTitle(written(null, '\n今晚停机。\n两小时。')), '今晚停机。');
  });
}
