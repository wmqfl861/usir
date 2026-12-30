// SPDX-License-Identifier: AGPL-3.0-only

// The operator of a server of the development environment (tools/dev/env.sh
// up) deletes a message in a community, closes it, takes that back, and
// suspends the account of its owner, who finds out why in the app: the same
// scenarios as in test/features/communities/scenario_test.dart and
// test/features/account/scenario_test.dart, on a real core library. In between
// the operator of the directory removes the community from it. That the
// message is gone and that the community is being closed the phone hears from
// the server, and asks why once the owner wants to know. Of the suspension
// nothing tells it; it asks once the server has refused something.
//
// Somebody else reports a community, and finds out in the app that the operator
// has acted on it (test/features/reports/scenario_test.dart).
//
// tests/e2e/wp10/app_suspended.py runs it on this machine, with a session of
// each operator (USIR_DEV_OPERATOR, USIR_DEV_DIRECTORY_OPERATOR).

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/communities.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';

import '../test/scenarios/communities.dart';
import '../test/scenarios/email_sign_up.dart';
import '../test/scenarios/messages.dart';
import '../test/scenarios/reports.dart';
import '../test/scenarios/suspension.dart';
import '../test/support/clipboard.dart';
import '../test/support/core_harness.dart';
import '../test/support/dev_server.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(loadHostCore);

  testWidgets('somebody finds out why the operator acts against them', (
    tester,
  ) async {
    final address =
        'suspended${DateTime.now().millisecondsSinceEpoch}@example.org';
    // The app asks the server about itself when it opens, and then only
    // every few minutes.
    const contact = 'help@example.org';
    await tester.runAsync(() => leaveContact(contact));
    addTearDown(() => leaveContact(null));
    final core = (await tester.runAsync(_open))!;
    await emailSignUp(
      tester,
      core,
      server: devServer,
      address: address,
      code: () => codeFromMail(address),
    );

    const hiking = '周末爬山';
    await makeCommunity(tester, name: hiking, mode: JoinMode.open);
    final communityId = (await tester.runAsync(() => _onlyCommunity(core)))!;
    const advert = '扫码付定金';
    const deleted = '这个二维码收了押金就不见了。\n要申诉就写信到 appeals@example.org。';
    await writeMessage(tester, advert);
    await tester.runAsync(
      () =>
          deleteMessage(communityId, advert, reason: 'scam', message: deleted),
    );
    await readWhyDeleted(tester, reason: ReportReason.scam, message: deleted);
    expect(find.text(advert), findsNothing);

    const closed = '说好免费的，去了要交钱。\n要申诉就写信到 appeals@example.org。';
    await tester.runAsync(
      () => closeCommunity(communityId, reason: 'scam', message: closed),
    );
    await readWhyClosing(tester, reason: ReportReason.scam, message: closed);
    await tester.runAsync(() => endClosing(communityId));
    await learnThatItStays(tester);

    const removed = '名字用的是市登山协会的。\n要申诉就写信到 appeals@example.org。';
    await enterCommunity(tester, name: hiking, mode: JoinMode.open);
    await listCommunity(tester, interest: '户外', tag: '新手友好');
    await tester.runAsync(
      () => removeFromDirectory(
        communityId,
        reason: 'impersonation',
        message: removed,
      ),
    );
    await readWhyRemoved(
      tester,
      tag: '爬山',
      reason: ReportReason.impersonation,
      message: removed,
    );

    final session = await tester.runAsync(() => core.sessionState().first);
    final userId = session!.userId!;
    const message = '你一直在催别人。\n要申诉就写信到 appeals@example.org。';
    await tester.runAsync(
      () => suspend(userId, reason: 'harassment', message: message),
    );
    addTearDown(() => endSuspension(userId));

    // The server refuses the name, so the one that others see comes back.
    const name = '小爬';
    Future<void> tap(String key) => tapWhenFound(tester, find.byKey(Key(key)));
    await tap('tab.me');
    await tap('me.profile');
    await tap('profile.name');
    await typeWhenFound(tester, find.byKey(const Key('name.field')), name);
    await tap('name.save');
    await tapWhenFound(tester, find.byType(BackButton));
    await readWhySuspended(
      tester,
      reason: ReportReason.harassment,
      message: message,
      address: contact,
    );
    await pumpUntilFound(tester, find.text('没有名字'));
    expect(find.text(name), findsNothing);
  });

  testWidgets('whoever reports a community finds out what came of it', (
    tester,
  ) async {
    final address =
        'reporter${DateTime.now().millisecondsSinceEpoch}@example.org';
    final core = (await tester.runAsync(_open))!;
    await emailSignUp(
      tester,
      core,
      server: devServer,
      address: address,
      code: () => codeFromMail(address),
    );

    const name = '周末拼车';
    watchClipboard(
      tester,
      text: await tester.runAsync(() => linkOfOthersCommunity(name)),
    );
    await joinByLink(tester, name: name, asksFirst: false);
    await reportCommunity(
      tester,
      reason: ReportReason.scam,
      comment: '收了押金就不见了',
      to: const [OperatorKind.ownServer],
    );
    Future<void> read(String status) => readWhatCameOfIt(
      tester,
      name: name,
      reason: ReportReason.scam,
      status: status,
    );
    await read('还没有处理');

    final reports = await tester.runAsync(() => core.reports().handedIn());
    await tester.runAsync(
      () => decide(reports!.items.single.reportId, outcome: 'action_taken'),
    );
    await read('采取了措施');
  });
}

/// The community that the account has.
Future<String> _onlyCommunity(UsirApp core) async {
  final list = await core.communities().communityList().first;
  final all = (list.single as CommunityListDiff_Reset).items;
  return all.single.communityId;
}

/// Opens the core library on a directory of its own.
Future<UsirApp> _open() async {
  final dir = await Directory.systemTemp.createTemp('usir-suspended-test-');
  addTearDown(() => dir.delete(recursive: true));
  return UsirApp.open(
    config: const AppConfig(appVersion: '0.0.0', locale: 'zh'),
    host: HostServices(
      dataDir: dir.path,
      cacheDir: dir.path,
      foreground: true,
      network: NetworkKind.unknown,
    ),
  );
}
