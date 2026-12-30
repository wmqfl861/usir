// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/me/own_data_page.dart';
import 'package:usir_app/features/me/privacy_page.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

void main() {
  setUpGoldens();

  Future<void> go(WidgetTester tester) => withClock(
    Clock.fixed(pictureTime),
    () => tapOn(tester, key('ownData.go')),
  );

  pageGolden('own_data', core: demoCore, page: () => const OwnDataPage());

  testWidgets('saves what the server has about the user', (tester) async {
    final core = await showOn(tester, demoPhone(), const PrivacyPage());
    final system = systemOf(tester);
    // Who is suspended may have it as well.
    core.phone.suspend(MockPhone.suspension());
    await settle(tester);
    await tapOn(tester, key('privacy.ownData'));
    expect(find.text('这个文件不加密'), findsOneWidget);

    system.closesDialog = true;
    await go(tester);
    expect(find.text('文件还没有存下来。'), findsOneWidget);
    system
      ..closesDialog = false
      ..fileError = const UsirError(
        kind: ErrorKind.internal,
        code: 'USIR_ARCHIVE_STORAGE_FULL',
        message: 'no space left',
      );
    await go(tester);
    expect(find.text('文件还没有存下来。'), findsNothing);
    expect(find.textContaining('存储空间不够'), findsOneWidget);
    system.fileError = null;
    await go(tester);
    expect(find.textContaining('存好了'), findsOneWidget);
    expect(system.keptTexts, ['U社资料 2026-07-01.json']);

    await tapOn(tester, key('ownData.done'));
    expect(find.byType(OwnDataPage), findsNothing);
  });

  testWidgets('says why there is none', (tester) async {
    final phone = demoPhone();
    final core = await showOn(tester, phone, const OwnDataPage());
    core.authApi.givesNoOwnData = true;
    await go(tester);
    expect(find.textContaining('请写信给它的运营者'), findsOneWidget);
    expect(systemOf(tester).keptTexts, isEmpty);

    phone.serverError = UsirError(
      kind: ErrorKind.rateLimited,
      code: 'M_LIMIT_EXCEEDED',
      message: 'too many',
      retryAfterMs: BigInt.from(const Duration(minutes: 25).inMilliseconds),
    );
    await go(tester);
    expect(find.textContaining('请写信给它的运营者'), findsNothing);
    expect(find.text('操作太频繁了，请 25 分钟后再试。'), findsOneWidget);
  });

  testWidgets('says how much has come when it takes a while', (tester) async {
    final core = await showOn(tester, demoPhone(), const OwnDataPage());
    core.authApi.holdOwnData = true;
    final system = systemOf(tester);
    await tester.ensureVisible(key('ownData.go'));
    await tester.tap(key('ownData.go'));
    // Mostly it is there in a moment, so the page waits before it changes.
    await tester.pump(const Duration(milliseconds: 900));
    expect(find.text('这个文件不加密'), findsOneWidget);
    expect(system.screenStaysOn, isFalse);
    await settle(tester);
    expect(find.textContaining('不要离开这一页'), findsOneWidget);
    expect(find.text('正在取你的资料'), findsOneWidget);
    // The phone must not fall asleep, which would break it off.
    expect(system.screenStaysOn, isTrue);
    final task = core.authApi.ownDataExports.single;
    task.report(
      TaskProgress(done: BigInt.from(3565158), stage: 'pages', total: null),
    );
    await settle(tester);
    expect(find.text('取到了 3.4 MB'), findsOneWidget);

    task.finish();
    await settle(tester);
    expect(find.textContaining('不要离开这一页'), findsNothing);
    expect(find.textContaining('存好了'), findsOneWidget);
    expect(system.screenStaysOn, isFalse);
  });

  testWidgets('stops when the user says so', (tester) async {
    final core = await showOn(tester, demoPhone(), const OwnDataPage());
    core.authApi.holdOwnData = true;
    await go(tester);
    // Nobody leaves it by accident.
    await tester.binding.handlePopRoute();
    await settle(tester);
    await tapOn(tester, key('transfer.stop'));
    expect(core.authApi.ownDataExports.single.cancelRequested, isTrue);
    expect(key('ownData.go'), findsOneWidget);
    expect(find.byType(ErrorNotice), findsNothing);
    expect(systemOf(tester).keptTexts, isEmpty);
  });

  testWidgets('stops when the user leaves at once', (tester) async {
    final core = await showOn(tester, demoPhone(), const PrivacyPage());
    core.authApi.holdOwnData = true;
    await tapOn(tester, key('privacy.ownData'));
    await tester.ensureVisible(key('ownData.go'));
    await tester.tap(key('ownData.go'));
    await tester.pump();
    await tester.binding.handlePopRoute();
    await settle(tester);
    expect(core.authApi.ownDataExports.single.cancelRequested, isTrue);
    expect(find.byType(PrivacyPage), findsOneWidget);
    // Nobody is asked where to put it.
    expect(systemOf(tester).keptTexts, isEmpty);
  });

  testWidgets('needs a login', (tester) async {
    final phone = demoPhone();
    await showOn(tester, phone, const PrivacyPage());
    Future<void> toTheEnd() async {
      await tester.drag(find.byType(PrivacyPage), const Offset(0, -5000));
      await settle(tester);
    }

    await toTheEnd();
    expect(key('privacy.ownData'), findsOneWidget);
    phone.endSession(SessionReason.loggedOut);
    await settle(tester);
    await toTheEnd();
    expect(key('privacy.ownData'), findsNothing);
    expect(key('privacy.blocked'), findsOneWidget);
  });
}
