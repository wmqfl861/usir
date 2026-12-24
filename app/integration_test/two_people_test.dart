// SPDX-License-Identifier: AGPL-3.0-only

// Two people with accounts on two servers of the development environment
// (tools/dev/env.sh up), each with the app on a real core library of their
// own, meet in communities and come to a private chat: the same scenarios as
// in test/features/communities/scenario_test.dart and
// test/features/messages/scenario_test.dart.
//
// tests/e2e/wp8/ runs it, on this machine with the core library built for it
// and on the Android emulator with the one in the package: both share the
// phone then, each with a data directory of their own.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/library.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../test/scenarios/communities.dart';
import '../test/scenarios/email_sign_up.dart';
import '../test/scenarios/private_chats.dart';
import '../test/support/clipboard.dart';
import '../test/support/core_harness.dart';
import '../test/support/dev_server.dart';

/// The other server of the development environment.
const _otherServer = 'hs2.usir.test';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(Platform.isAndroid ? loadCoreLibrary : loadHostCore);

  testWidgets('people from two servers meet and come to a private chat', (
    tester,
  ) async {
    final now = DateTime.now().millisecondsSinceEpoch;
    watchClipboard(tester);

    // Anybody can join the first one.
    final hiking = '周末爬山 $now';
    final owner = await _signUp(tester, 'owner$now', devServer);
    await makeCommunity(tester, name: hiking, mode: JoinMode.open);
    await copyCommunityLink(tester);

    final guest = await _signUp(tester, 'guest$now', _otherServer);
    await joinByLink(tester, name: hiking, asksFirst: true);
    await takeNickname(tester, nickname: '小本');

    await _show(tester, owner);
    await enterCommunity(tester, name: hiking, mode: JoinMode.open);
    await findMember(tester, nickname: '小本');

    // The owner lets people into the second one.
    final reading = '读书会 $now';
    const question = '为什么想加入？';
    const answer = '喜欢读科幻';
    await _show(tester, owner);
    await makeCommunity(tester, name: reading, mode: JoinMode.approval);
    await askApplicants(tester, question: question);
    await copyCommunityLink(tester);

    await _show(tester, guest);
    await applyByLink(
      tester,
      name: reading,
      question: question,
      answer: answer,
      asksFirst: true,
    );

    await _show(tester, owner);
    await approveApplicant(tester, name: reading, answer: answer);

    await _show(tester, guest);
    await enterCommunity(tester, name: reading, mode: JoinMode.approval);

    // The guest asks the owner for a private chat, first with a note that was
    // not finished.
    const unfinished = '你好，我是';
    const note = '你好，我是读书会里的小本';
    await _show(tester, owner);
    await copyAccountId(tester);
    await _show(tester, guest);
    await askForChat(tester, name: '小本', note: unfinished);
    await _show(tester, owner);
    await findRequest(tester, name: '小本', note: unfinished);

    await _show(tester, guest);
    await takeRequestBack(tester);
    await _show(tester, owner);
    await findNoChat(tester);

    await _show(tester, guest);
    await askForChat(tester, note: note);
    await _show(tester, owner);
    await acceptRequest(tester, name: '小本', note: note);
  });
}

/// Shows the app of the one with [core], from the tabs on.
Future<void> _show(WidgetTester tester, UsirApp core) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pumpWidget(UsirShell(core: core, locale: const Locale('zh')));
}

/// Starts the app of somebody new, who signs up on [server].
Future<UsirApp> _signUp(WidgetTester tester, String who, String server) async {
  await tester.pumpWidget(const SizedBox());
  final core = (await tester.runAsync(_open))!;
  final address = '$who@example.org';
  await emailSignUp(
    tester,
    core,
    server: server,
    address: address,
    code: () => codeFromMail(address),
    keepsRecoveryKey: false,
  );
  return core;
}

/// Opens the core library on a directory of its own, as on a phone of its own.
Future<UsirApp> _open() async {
  final dir = await Directory.systemTemp.createTemp('usir-communities-test-');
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
