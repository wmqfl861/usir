// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/features/me/own_data_page.dart';
import 'package:usir_app/features/me/privacy_page.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

/// A server that does not answer until it is told to.
class _SlowServer extends MockAuthApi {
  final answer = Completer<bool>();

  @override
  Future<bool> exportOwnData({required String path}) => answer.future;
}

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

  testWidgets('asks nobody who has left where to put it', (tester) async {
    final phone = demoPhone();
    final server = _SlowServer();
    await showOn(tester, phone, const PrivacyPage(), auth: server);
    final system = systemOf(tester);
    await tapOn(tester, key('privacy.ownData'));
    await go(tester);
    await goBack(tester);
    server.answer.complete(true);
    await settle(tester);
    expect(system.keptTexts, isEmpty);
    expect(find.byType(PrivacyPage), findsOneWidget);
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
