// SPDX-License-Identifier: AGPL-3.0-only

// The page about the messages and changing phones, and the contacts and
// communities as a text.

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/backup.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/backup/backup_file_page.dart';
import 'package:usir_app/features/backup/backup_page.dart';
import 'package:usir_app/features/backup/export_backup_page.dart';
import 'package:usir_app/features/backup/export_contacts_page.dart';
import 'package:usir_app/features/moving/bring_over_page.dart';
import 'package:usir_app/features/moving/send_page.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../me/pages.dart';

void main() {
  setUpGoldens();

  pageGolden(
    'backup',
    core: () => MockUsirApp(phone: MockPhone.regular()),
    page: () => const BackupPage(),
  );

  pageGolden(
    'backup_contacts',
    page: () => const ExportContactsPage(),
    core: () => MockUsirApp(phone: MockPhone.regular()),
    act: (tester) => tapOn(tester, key('contacts.go')),
  );

  testWidgets('leads to the pages about files', (tester) async {
    final core = await showOn(tester, MockPhone.regular(), const BackupPage());
    for (final (row, page) in [
      ('backup.export', ExportBackupPage),
      ('backup.open', OpenBackupPage),
      ('backup.bringOver', BringOverPage),
      ('backup.contacts', ExportContactsPage),
    ]) {
      await tapOn(tester, key(row));
      expect(find.byType(page), findsOneWidget, reason: row);
      await goBack(tester);
    }
    await tapOn(tester, key('backup.send'));
    expect(find.byType(SendPage), findsOneWidget);
    await tapOn(tester, find.byType(CloseButton));
    for (final suspension in [null, MockPhone.suspension()]) {
      core.phone.suspend(suspension);
      await settle(tester);
      expect(find.text('导入到这个账号，或者只打开来看'), findsOneWidget);
      expect(find.textContaining('这台手机先别退出登录'), findsOneWidget);
    }
    // Nothing goes into an account that is only here to be read.
    core.phone.endSession(SessionReason.loggedOut);
    await settle(tester);
    expect(find.text('不用登录也能看'), findsOneWidget);
    expect(key('backup.bringOver'), findsNothing);
    expect(key('backup.send'), findsNothing);
  });

  testWidgets('writes down the contacts and communities', (tester) async {
    final core = await showOn(
      tester,
      // Also after the account is gone.
      MockPhone.regular()..endSession(SessionReason.accountDeleted),
      const BackupPage(),
    );
    core.backupApi.contacts = const ContactsReport(contacts: 7, communities: 3);
    final system = systemOf(tester);
    await tapOn(tester, key('backup.contacts'));
    expect(find.text('这份文本不加密'), findsOneWidget);
    Future<void> go() => withClock(
      Clock.fixed(pictureTime),
      () => tapOn(tester, key('contacts.go')),
    );

    system.closesDialog = true;
    await go();
    expect(find.text('文件还没有存下来。'), findsOneWidget);
    expect(
      core.backupApi.contactsWords,
      const ContactsWords(
        title:
            '2026年7月1日 14:30 从 U社 导出的联系人和社群。\n'
            '在装了 U社 的手机上点开链接，就能重新找到他们。',
        contacts: '联系人',
        communities: '社群',
      ),
    );
    system
      ..closesDialog = false
      ..fileError = const UsirError(
        kind: ErrorKind.internal,
        code: 'USIR_ARCHIVE_STORAGE_FULL',
        message: 'no space left',
      );
    await go();
    expect(find.text('文件还没有存下来。'), findsNothing);
    expect(find.textContaining('存储空间不够'), findsOneWidget);
    system.fileError = null;
    await go();
    expect(find.text('存好了：7 个联系人，3 个社群'), findsOneWidget);
    expect(system.keptTexts, ['U社联系人和社群 2026-07-01.txt']);

    await tapOn(tester, key('contacts.done'));
    expect(find.byType(ExportContactsPage), findsNothing);
  });

  testWidgets('makes no file of nobody', (tester) async {
    final core = await showOn(
      tester,
      MockPhone.regular(),
      const ExportContactsPage(),
    );
    final system = systemOf(tester);
    core.backupApi.contacts = const ContactsReport(contacts: 0, communities: 0);
    await tapOn(tester, key('contacts.go'));
    expect(find.textContaining('你还没有联系人'), findsOneWidget);
    expect(system.keptTexts, isEmpty);
    expect(find.text('文件还没有存下来。'), findsNothing);

    core.backupApi.contacts = const ContactsReport(contacts: 0, communities: 1);
    await tapOn(tester, key('contacts.go'));
    expect(find.textContaining('你还没有联系人'), findsNothing);
    expect(find.text('存好了：0 个联系人，1 个社群'), findsOneWidget);
  });
}
