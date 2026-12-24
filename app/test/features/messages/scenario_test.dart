// SPDX-License-Identifier: AGPL-3.0-only

// The scenario of the private chats on the mock core. The same one runs with
// two people on two real servers (integration_test/two_people_test.dart).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../scenarios/private_chats.dart';
import '../../support/clipboard.dart';

/// The app of an account that has [name], if any.
MockUsirApp _app(String userId, {String? name}) => MockUsirApp(
  phone: MockPhone(
    session: SessionState(phase: SessionPhase.signedIn, userId: userId),
    profile: OwnProfile(userId: userId, name: name),
  ),
);

/// Shows the app of somebody else than before, from the tabs on.
Future<void> _show(WidgetTester tester, UsirApp core) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pumpWidget(UsirShell(core: core, locale: const Locale('zh')));
}

void main() {
  testWidgets('two people come to a private chat', (tester) async {
    const first = '你好，我们在爬山的社群里见过';
    const second = '刚才那条写错了，我是周六一起爬山的小本';
    final copied = watchClipboard(tester);
    const adas = '@ada:usir.test';
    final ada = _app(adas, name: '小艾');
    await _show(tester, ada);
    await copyAccountId(tester);
    expect(copied, [adas]);

    const bens = '@ben:other.test';
    final ben = _app(bens);
    await _show(tester, ben);
    await askForChat(tester, name: '小本', note: first);

    // The servers hand on the request, and that it was taken back.
    final request = ada.chatsApi.receiveRequest(
      from: bens,
      name: '小本',
      note: first,
    )!;
    await _show(tester, ada);
    await findRequest(tester, name: '小本', note: first);
    await _show(tester, ben);
    await takeRequestBack(tester);
    await ada.chatsApi.deleteChat(chatId: request);
    await _show(tester, ada);
    await findNoChat(tester);

    await _show(tester, ben);
    await askForChat(tester, note: second);
    ada.chatsApi.receiveRequest(from: bens, name: '小本', note: second);
    await _show(tester, ada);
    await acceptRequest(tester, name: '小本', note: second);
    ben.chatsApi.answerRequest(
      ben.chatsApi.chats.single.chatId,
      accepted: true,
    );
    await _show(tester, ben);
    await enterChat(tester);
  });
}
