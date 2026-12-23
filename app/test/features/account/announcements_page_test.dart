// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_account.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/features/account/announcements_page.dart';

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

  test('without a title the first line stands for it', () {
    Announcement written(String? title, String body) => Announcement(
      id: 'a',
      title: title,
      body: body,
      language: 'zh',
      updatedAtMs: 0,
      unread: true,
    );
    expect(announcementTitle(written('维护', '今晚停机。')), '维护');
    expect(announcementTitle(written(null, '\n今晚停机。\n两小时。')), '今晚停机。');
  });
}
