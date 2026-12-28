// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_updates.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/updates/update_page.dart';
import 'package:usir_app/generated/usir_constants.g.dart';
import 'package:usir_app/shell/updates_scope.dart';

import '../../support/fake_system.dart';
import '../../support/fake_updates.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../me/pages.dart';

void main() {
  setUpGoldens();

  /// The updates of the app on the screen.
  FakeUpdates updatesOf(WidgetTester tester) =>
      UpdatesScope.of(tester.element(find.byType(UpdatePage)))! as FakeUpdates;

  for (final (name, updates, act) in [
    ('none', FakeUpdates.new, null),
    ('new', () => FakeUpdates(newerVersion()), null),
    (
      'coming',
      () => FakeUpdates(newerVersion()),
      (WidgetTester tester) async {
        await tapOn(tester, key('updates.install'));
        updatesOf(tester).progress.value = 0.35;
        await settle(tester);
      },
    ),
    (
      'refused',
      () => FakeUpdates(newerVersion()),
      (WidgetTester tester) async {
        await tapOn(tester, key('updates.install'));
        updatesOf(tester).fail(MockUpdateErrors.packageRefused);
        await settle(tester);
      },
    ),
    (
      'waiting',
      () => FakeUpdates(newerVersion())..opensInstaller = false,
      (WidgetTester tester) async {
        await tapOn(tester, key('updates.install'));
        updatesOf(tester).finish();
        await settle(tester);
      },
    ),
    ('not_here', () => FakeUpdates(newerVersion(needsSdk: 31)), null),
    (
      'stuck',
      () => FakeUpdates(newerVersion(needsSdk: 31, mandatory: true)),
      null,
    ),
  ]) {
    pageGolden(
      'updates_$name',
      updates: updates,
      act: act,
      page: () => const UpdatePage(),
    );
  }

  pageGolden(
    'updates_too_old',
    updates: () => FakeUpdates(newerVersion(mandatory: true)),
    page: () => const UpdatePage(comesFirst: true),
  );

  /// Opens the page on [updates].
  Future<void> show(WidgetTester tester, FakeUpdates updates) =>
      showCore(tester, MockUsirApp(), const UpdatePage(), updates: updates);

  String heading(WidgetTester tester) =>
      tester.widget<StepPage>(find.byType(StepPage)).heading;

  String install(WidgetTester tester) =>
      tester.widget<UsirButton>(key('updates.install')).label;

  testWidgets('asks the website when it opens, and again', (tester) async {
    final updates = FakeUpdates()..problem = MockErrors.offline;
    await show(tester, updates);
    expect(updates.looks, 1);
    expect(find.textContaining('连不上服务器'), findsOneWidget);

    updates.problem = MockUpdateErrors.listRefused;
    await tapOn(tester, key('updates.look'));
    expect(find.textContaining('官网给的版本信息不对'), findsOneWidget);

    updates.problem = null;
    await tapOn(tester, key('updates.look'));
    expect(heading(tester), '已经是最新的版本');

    updates.published = newerVersion();
    await tapOn(tester, key('updates.look'));
    expect(updates.looks, 4);
    expect(heading(tester), '有新版本');
    expect(find.text('群文件可以按名字找了'), findsOneWidget);
    expect(find.text('修好了几处断线的问题'), findsOneWidget);
    expect(find.textContaining('版本 1.2.0，2026年6月20日发布'), findsOneWidget);
  });

  testWidgets('shows what the app knows, also while the website is down', (
    tester,
  ) async {
    final updates = FakeUpdates(newerVersion())..problem = MockErrors.offline;
    await show(tester, updates);
    expect(updates.looks, 1);
    expect(heading(tester), '有新版本');
    expect(find.byType(ErrorNotice), findsNothing);
  });

  testWidgets('brings the version and has the phone install it', (
    tester,
  ) async {
    final updates = FakeUpdates(newerVersion());
    await show(tester, updates);
    expect(install(tester), '下载并安装');
    await tapOn(tester, key('updates.install'));
    expect(key('updates.install'), findsNothing);
    expect(systemOf(tester).screenStaysOn, isTrue);

    updates.progress.value = 0.5;
    await tester.pump();
    final line = tester.widget<ProgressLine>(find.byType(ProgressLine));
    expect((line.value, line.detail), (0.5, '22.6 MB，共 45.2 MB'));

    updates.finish();
    await settle(tester);
    expect(updates.installs, 1);
    expect(systemOf(tester).screenStaysOn, isFalse);

    // The user has said no, and changes their mind.
    expect(install(tester), '安装');
    await tapOn(tester, key('updates.install'));
    expect((updates.downloads, updates.installs), (1, 2));
  });

  testWidgets('stops the download', (tester) async {
    final updates = FakeUpdates(newerVersion());
    await show(tester, updates);
    await tapOn(tester, key('updates.install'));
    await tapOn(tester, key('updates.stop'));
    expect(updates.installs, 0);
    expect(find.byType(ErrorNotice), findsNothing);
    expect(install(tester), '下载并安装');
  });

  testWidgets('says why the version did not come', (tester) async {
    final updates = FakeUpdates(newerVersion());
    await show(tester, updates);
    for (final (error, text) in [
      (MockUpdateErrors.packageRefused, '不是 U社 发布的那一个'),
      (MockErrors.storageFull, '存储空间不够'),
      (MockErrors.offline, '连不上服务器'),
    ]) {
      await tapOn(tester, key('updates.install'));
      updates.fail(error);
      await settle(tester);
      expect(find.textContaining(text), findsOneWidget, reason: error.code);
    }
    expect(updates.installs, 0);
  });

  testWidgets('helps where the phone does not go on', (tester) async {
    final updates = FakeUpdates(newerVersion())..opensInstaller = false;
    await show(tester, updates);
    await tapOn(tester, key('updates.install'));
    updates.finish();
    await settle(tester);
    expect(find.text('下载好了，还没有安装'), findsOneWidget);
    await tapOn(tester, key('updates.website'));
    expect(systemOf(tester).opened, [
      'https://${UsirConstants.websiteDomain}/download',
    ]);

    // The user had only left the app.
    updates.opensInstaller = true;
    await tapOn(tester, key('updates.install'));
    expect(find.text('下载好了，还没有安装'), findsNothing);
    expect((updates.downloads, updates.installs), (1, 2));
  });

  testWidgets('a download goes on without the page', (tester) async {
    final updates = FakeUpdates(newerVersion());
    await show(tester, updates);
    await tapOn(tester, key('updates.install'));
    updates.progress.value = 0.5;
    // Another one.
    await show(tester, updates);
    expect(find.byType(ProgressLine), findsOneWidget);
    updates.finish();
    await settle(tester);
    expect((updates.downloads, updates.installs), (1, 1));
    expect(key('updates.install'), findsOneWidget);
  });

  testWidgets('says that the phone is too old for the version', (tester) async {
    await show(tester, FakeUpdates(newerVersion(needsSdk: 31)));
    expect(find.textContaining('要安卓 12 或更新的系统'), findsOneWidget);
    expect(find.textContaining('可以接着用'), findsOneWidget);
    expect(key('updates.install'), findsNothing);
  });

  test('names the versions of Android as people do', () {
    expect(
      {
        for (final sdk in [24, 25, 26, 27, 28, 31, 32, 33, 36])
          sdk: androidVersion(sdk),
      },
      {
        24: '7.0',
        25: '7.1',
        26: '8.0',
        27: '8.1',
        28: '9',
        31: '12',
        32: '12L',
        33: '13',
        36: '16',
      },
    );
  });
}
