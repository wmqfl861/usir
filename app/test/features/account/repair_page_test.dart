// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/generated/api/task.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/archive_unavailable_page.dart';
import 'package:usir_app/features/account/read_only_page.dart';
import 'package:usir_app/features/account/repair_page.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/recovery/recovery_page.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

final _strip = key('banner.damaged');
final _go = key('repair.go');
final _done = key('repair.done');

/// The app of an account that is in use, and a part of whose history cannot
/// be read.
MockUsirApp _damaged([MockPhone? phone]) {
  final core = MockUsirApp(
    phone: phone ?? MockPhone.regular(recovery: RecoveryState.key),
  );
  core.phone.archive.value = const ArchiveState(damaged: true);
  return core;
}

TaskProgress _progress(int done, int total) => TaskProgress(
  done: BigInt.from(done),
  total: BigInt.from(total),
  stage: 'pages',
);

void main() {
  setUpGoldens();

  pageGolden(
    'repair',
    // The user hears that they have no recovery key.
    core: () => _damaged(MockPhone.regular()),
    page: () => const RepairPage(),
  );

  late MockUsirApp core;
  pageGolden(
    'repair_under_way',
    core: () => core = _damaged()..authApi.holdRepair = true,
    page: () => const RepairPage(),
    act: (tester) async {
      await tapOn(tester, _go);
      core.authApi.repairs.single.report(_progress(40, 100));
    },
  );

  pageGolden(
    'repaired',
    core: () => _damaged()
      ..authApi.losses = const ArchiveLosses(messages: 12, settings: true)
      ..authApi.repairEndsLogin = true,
    page: () => const RepairPage(),
    act: (tester) => tapOn(tester, _go),
  );

  testWidgets('saves what can be read while the account is in use', (
    tester,
  ) async {
    final core = _damaged()
      ..authApi.holdRepair = true
      ..authApi.losses = const ArchiveLosses(messages: 1, settings: false);
    await startApp(tester, core);
    await tapOn(tester, _strip);
    expect(find.textContaining('用恢复密钥、恢复密码或者备份文件'), findsOneWidget);
    expect(key('repair.recovery'), findsNothing);

    // Nobody leaves it by accident, and stopping it changes nothing.
    await tapOn(tester, _go);
    await tester.binding.handlePopRoute();
    await settle(tester);
    expect(find.textContaining('不要离开这一页'), findsOneWidget);
    await tapOn(tester, key('transfer.stop'));
    expect(core.authApi.repairs.single.cancelRequested, isTrue);
    expect(find.byType(ErrorNotice), findsNothing);

    await tapOn(tester, _go);
    core.authApi.repairs.last.finish();
    await settle(tester);
    expect(find.text('有 1 条消息没能找回，其余的都在。'), findsOneWidget);
    expect(find.text('看一眼设置'), findsNothing);
    await tapOn(tester, _done);
    expect(find.byType(HomeTabs), findsOneWidget);
    expect(_strip, findsNothing);
    expect(key('banner.repaired'), findsNothing);
  });

  testWidgets('brings back an account that could not be opened', (
    tester,
  ) async {
    final core = MockUsirApp(
      phone: MockPhone.keyIdentity()..endSession(SessionReason.archiveDamaged),
    );
    await startApp(tester, core);
    await tapOn(tester, key('archive.repair'));
    expect(find.textContaining('密钥还在这台手机上'), findsOneWidget);
    await tapOn(tester, _go);
    // The tabs are there by now, below the last word about it.
    expect(core.session.value.phase, SessionPhase.signedIn);
    expect(find.text('聊天记录一条也没有少。'), findsOneWidget);
    await tapOn(tester, _done);
    expect(find.byType(HomeTabs), findsOneWidget);
  });

  testWidgets('leads to the login when that is lost', (tester) async {
    final core = _damaged()
      ..authApi.repairEndsLogin = true
      ..authApi.losses = const ArchiveLosses(messages: 0, settings: true);
    await startApp(tester, core);
    await tapOn(tester, _strip);
    await tapOn(tester, _go);
    expect(find.text('看一眼设置'), findsOneWidget);
    await tapOn(tester, key('repair.logIn'));
    expect(find.byType(ReadOnlyPage), findsOneWidget);
    expect(core.phone.archive.value.lost, isNull);
    await goBack(tester);
    expect(find.text('要重新登录，才能收发消息'), findsOneWidget);
  });

  testWidgets('offers a recovery key first', (tester) async {
    await startApp(tester, _damaged(MockPhone.regular()));
    await tapOn(tester, _strip);
    await tapOn(tester, key('repair.recovery'));
    expect(find.byType(ChangeRecoveryPage), findsOneWidget);
  });

  testWidgets('says nothing of a login where there is none', (tester) async {
    final core = _damaged(MockPhone.regular());
    core.phone.endSession(SessionReason.loggedOut);
    await startApp(tester, core);
    await tapOn(tester, _strip);
    expect(find.text('读不出来的找不回来'), findsOneWidget);
    expect(find.text('可能要重新登录一次'), findsNothing);
    // Nor of messages that go out afterwards.
    expect(find.text('记录很多的话，要久一点。'), findsOneWidget);
    expect(key('repair.recovery'), findsNothing);
  });

  testWidgets('says why it did not go through', (tester) async {
    final core = MockUsirApp(phone: MockPhone.regular());
    core.phone.endSession(SessionReason.archiveDamaged);
    await startApp(tester, core);
    await tapOn(tester, key('archive.repair'));
    UsirError error(ErrorKind kind, String code) =>
        UsirError(kind: kind, code: code, message: 'mock');
    for (final (error, says) in [
      (MockErrors.storageFull, '和现在的记录差不多大'),
      (error(ErrorKind.unavailable, CoreErrorCodes.timeout), '做完以前不要离开 App'),
      (error(ErrorKind.internal, CoreErrorCodes.archiveUnreadable), '修不好了'),
      (MockErrors.notFound, '修不好了'),
      (MockErrors.archiveBusy, '正在被占用'),
    ]) {
      core.authApi.repairError = error;
      await tapOn(tester, _go);
      expect(find.textContaining(says), findsOneWidget, reason: error.code);
    }
    await goBack(tester);
    expect(find.byType(ArchiveUnavailablePage), findsOneWidget);
  });

  testWidgets('says later what was lost, until the user has seen it', (
    tester,
  ) async {
    final core = MockUsirApp(phone: MockPhone.regular());
    const lost = ArchiveLosses(messages: 3, settings: false);
    core.phone.archive.value = const ArchiveState(damaged: false, lost: lost);
    await startApp(tester, core);
    await tapOn(tester, key('banner.repaired'));
    expect(find.text('有 3 条消息没能找回，其余的都在。'), findsOneWidget);
    expect(core.phone.archive.value.lost, lost);
    await goBack(tester);
    expect(core.phone.archive.value.lost, isNull);
    expect(key('banner.repaired'), findsNothing);
  });

  testWidgets('stops when the user leaves at once', (tester) async {
    final core = _damaged()..authApi.holdRepair = true;
    await startApp(tester, core);
    await tapOn(tester, _strip);
    await tester.tap(_go);
    await tester.binding.handlePopRoute();
    await settle(tester);
    expect(core.authApi.repairs.single.cancelRequested, isTrue);
    expect(_strip, findsOneWidget);
  });
}
