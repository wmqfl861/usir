// SPDX-License-Identifier: AGPL-3.0-only

// The scenario of the private chats on the mock core. The same one runs with
// two people on two real servers (integration_test/two_people_test.dart).

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../scenarios/messages.dart';
import '../../scenarios/private_chats.dart';
import '../../support/clipboard.dart';
import '../../support/fake_system.dart';
import '../../support/pictures.dart' show plainPicture;
import 'pages.dart' show chatWith, knowPeer;

/// The app of an account that has [name], if any.
MockUsirApp _app(String userId, {String? name, MockChatsApi? chats}) =>
    MockUsirApp(
      phone: MockPhone(
        session: SessionState(phase: SessionPhase.signedIn, userId: userId),
        profile: OwnProfile(userId: userId, name: name),
      ),
      chats: chats,
    );

/// Shows the app of somebody else than before, from the tabs on. The phone
/// does [system] for it.
Future<void> _show(
  WidgetTester tester,
  UsirApp core, {
  SystemServices system = const NoSystemServices(),
}) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pumpWidget(
    UsirShell(core: core, system: system, locale: const Locale('zh')),
  );
}

/// Two people who have a private chat. What one of them sends gets to the
/// other at once; every picture shows [picture].
class _TwoPeople {
  _TwoPeople({required this.picture}) {
    _connect(ada.conversation, ben.conversation, sender: '小艾');
    _connect(ben.conversation, ada.conversation, sender: '小本');
  }

  final ada = _Person('@ada:usir.test', peer: '小本');
  final ben = _Person('@ben:other.test', peer: '小艾');
  final Uint8List picture;

  /// The way it takes, and the one that all after it take.
  var path = MessagePath.direct;
  MessagePath? then;

  void _connect(
    MockConversation from,
    MockConversation to, {
    required String sender,
  }) => from.onSend = (messageId) {
    if (from.message(messageId)!.content is MessageContent_Image) {
      from.mediaBytes[messageId] = picture;
      to.mediaBytes[messageId] = picture;
      from.finishTransfer(messageId);
    }
    final sent = from.message(messageId)!;
    to.receive(
      MessageView(
        messageId: messageId,
        sender: MessageSender(memberId: 'peer', name: sender),
        outgoing: false,
        sentAtMs: sent.sentAtMs,
        content: sent.content,
        quote: sent.quote,
        mentionsMe: false,
        path: path,
        actions: const [MessageAction.quote, MessageAction.forward],
      ),
    );
    from.setSending(messageId, const SendState.delivered(), path: path);
    path = then ?? path;
  };
}

/// Somebody with the app, who has a chat with somebody else.
class _Person {
  _Person(this.userId, {required this.peer}) {
    chats.conversations['chat'] = conversation;
  }

  final String userId;

  /// What they call the other one.
  final String peer;

  late final conversation = MockConversation(userId);
  late final chats = MockChatsApi(chats: [chatWith(name: peer)]);
  late final app = _app(userId, chats: chats);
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

    await copyAccountLink(tester);
    knowPeer(ben, link: copied.last, peer: ada);
    await _show(tester, ben);
    await askForChat(tester, note: second, byLink: true);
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

  testWidgets('two people write to each other', (tester) async {
    const question = '周六去爬山吗？';
    const answer = '去，几点出发？';
    const mistake = '这条写错了';
    const relayed = ['八点，在南门见', '穿好走路的鞋'];
    const yellow = Color(0xffc9a227);
    final picture = await plainPicture(tester, yellow);
    final people = _TwoPeople(picture: picture);
    final _TwoPeople(:ada, :ben) = people;
    final adasPhone = FakeSystem(ada.app)..pictures = [FakePicture(picture)];
    final bensPhone = FakeSystem(ben.app);
    await _show(tester, ada.app);
    await enterChat(tester);
    expect(
      await writeMessageBy(tester, path: MessagePath.direct, texts: [question]),
      question,
    );
    await findMarks(tester, question, ['直连', '已送达']);

    await _show(tester, ben.app);
    await enterChat(tester);
    await answerMessage(tester, to: question, text: answer);
    await writeMessage(tester, mistake);
    final written = ben.conversation.items.last as TimelineItem_Message;
    await takeMessageBack(tester, mistake);
    // The other phone hears of it.
    ada.conversation.recallByOther(written.message.messageId);

    await _show(tester, ada.app, system: adasPhone);
    await enterChat(tester);
    await findAnswer(tester, to: question, text: answer);
    await findTakenBack(tester, line: '对方撤回了一条消息');
    await sendPicture(tester, marks: const ['直连', '已送达']);
    final shown = ada.conversation.items.last as TimelineItem_Message;

    await _show(tester, ben.app, system: bensPhone);
    await enterChat(tester);
    await findPicture(tester, color: yellow);
    await keepPicture(tester);
    expect(bensPhone.savedPictures, hasLength(1));

    await _show(tester, ada.app);
    await enterChat(tester);
    await takePictureBack(tester);
    ben.conversation.recallByOther(shown.message.messageId);

    // The first one does not wait until they are connected.
    await hideAddress(tester);
    people.path = MessagePath.server;
    people.then = MessagePath.relayed;
    final found = await writeMessageBy(
      tester,
      path: MessagePath.relayed,
      texts: relayed,
    );
    expect(found, relayed.last);
    await findMarks(tester, relayed.first, ['经服务器', '已送达']);
    await findMarks(tester, relayed.last, ['经中继', '已送达']);
  });
}
