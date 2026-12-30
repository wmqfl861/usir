// SPDX-License-Identifier: AGPL-3.0-only

// Two people with accounts on two servers of the development environment
// (tools/dev/env.sh up), each with the app on a real core library of their
// own, meet in communities, see the picture of one, write to each other in the
// channels, share a picture and a file there and take them back, make room on
// the phone, come to a private chat, write to each other and send a picture
// there, too, and report something to the operators: the same scenarios as in
// test/features/communities/scenario_test.dart,
// test/features/messages/scenario_test.dart and
// test/features/reports/scenario_test.dart. One of them reads the chat in a
// backup file, brings everything back with it, and writes down the contacts
// and communities, as in test/shell/usir_shell_test.dart, which also makes
// room.
//
// tests/e2e/wp8/ runs it, on this machine with the core library built for it
// and on the Android emulator with the one in the package: both share the
// phone then, each with a data directory of their own. Afterwards
// tests/e2e/wp10/app_report.py looks for the three reports, with the same
// words, where the operators see them.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/library.dart';
import 'package:usir_app/generated/usir_constants.g.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../test/scenarios/back_up.dart';
import '../test/scenarios/communities.dart';
import '../test/scenarios/email_sign_up.dart';
import '../test/scenarios/make_room.dart';
import '../test/scenarios/messages.dart';
import '../test/scenarios/private_chats.dart';
import '../test/scenarios/reports.dart';
import '../test/support/clipboard.dart';
import '../test/support/core_harness.dart';
import '../test/support/dev_server.dart';
import '../test/support/pictures.dart';

/// The other server of the development environment.
const _otherServer = 'hs2.usir.test';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(Platform.isAndroid ? loadCoreLibrary : loadHostCore);

  testWidgets('people from two servers meet and write to each other', (
    tester,
  ) async {
    final now = DateTime.now().millisecondsSinceEpoch;
    watchClipboard(tester);
    final ownersFiles = FilesOnPhone(await _newDirectory());
    final guestsFiles = FilesOnPhone(await _newDirectory());

    // Anybody can join the first one, and find it in the public directory.
    final hiking = '周末爬山 $now';
    final owner = await _signUp(tester, 'owner$now', devServer);
    await makeCommunity(tester, name: hiking, mode: JoinMode.open);
    await listCommunity(tester, interest: '户外', tag: '新手友好');

    const greeting = '大家好，我是新来的';
    const welcome = '欢迎！';
    final guest = await _signUp(tester, 'guest$now', _otherServer);
    await joinFromDirectory(tester, name: hiking);
    await takeNickname(tester, nickname: '小本');
    await writeMessage(tester, greeting);
    await findMarks(tester, greeting, ['已发出']);

    // The owner answers, and gives the community a picture. The guest finds
    // all of that further down.
    const green = Color(0xff3d7a4f);
    ownersFiles.picture = await plainPicture(tester, green);
    await _show(tester, owner, system: ownersFiles);
    await findUnread(tester, name: hiking, count: 1);
    await enterCommunity(tester, name: hiking, mode: JoinMode.open);
    await findMessage(tester, greeting, from: '小本');
    await answerMessage(tester, to: greeting, text: welcome);
    final plan = await mentionMember(tester, nickname: '小本', text: '周六一起去吗？');
    await findMember(tester, nickname: '小本');
    await changeCommunityPicture(tester);

    // The owner lets people into the second one, who get to it with its link.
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

    // The guest shares a file there, which goes from server to server.
    const list = '书单.txt';
    const books = '1. 银河系漫游指南\n2. 莱博维茨的赞歌\n';
    guestsFiles.keepText(list, books);
    await _show(tester, guest, system: guestsFiles);
    await findCommunityPicture(tester, name: hiking, color: green);
    await findUnread(tester, name: hiking, count: 2);
    await enterCommunity(tester, name: hiking, mode: JoinMode.open);
    await findAnswer(tester, to: greeting, text: welcome);
    await findMention(tester, plan, nickname: '小本');
    await _show(tester, guest, system: guestsFiles);
    await enterCommunity(tester, name: reading, mode: JoinMode.approval);
    await uploadGroupFile(tester, name: list);

    await _show(tester, owner, system: ownersFiles);
    await enterCommunity(tester, name: reading, mode: JoinMode.approval);
    await keepGroupFile(tester, name: list);
    expect(ownersFiles.keptText, books);

    // Nobody gets into the third one but by invitation, with their own link.
    final family = '家里人 $now';
    await _show(tester, guest);
    await copyAccountLink(tester);
    await _show(tester, owner);
    await makeCommunity(tester, name: family, mode: JoinMode.invite);
    await _show(tester, owner);
    await inviteByLink(tester, name: family);
    await _show(tester, guest);
    await acceptInvitation(tester, name: family, mode: JoinMode.invite);
    const arrival = '我进来了';
    await writeMessage(tester, arrival);

    // What is sent there is encrypted: so is the picture of the owner, which
    // the guest keeps, sends on to the first community, and reports.
    const blue = Color(0xff2f5d8a);
    ownersFiles.picture = await plainPicture(
      tester,
      blue,
      width: 1200,
      height: 900,
    );
    await _show(tester, owner, system: ownersFiles);
    await enterCommunity(tester, name: family, mode: JoinMode.invite);
    await findMessage(tester, arrival, from: nameless);
    await sendPicture(tester);

    await _show(tester, guest, system: guestsFiles);
    await enterCommunity(tester, name: family, mode: JoinMode.invite);
    await findPicture(tester, from: nameless, color: blue);
    await keepPicture(tester);
    final original = guestsFiles.photo!;
    final photo = await tester.runAsync(() => PictureData.of(original));
    expect(photo!.size, const Size(1200, 900));
    expect(photo.at(600, 450), isSameColorAs(blue, threshold: 0.03));

    // All of that takes up space on the guest's phone. Once cleared there, it
    // comes from the servers again.
    guestsFiles
      ..photo = null
      ..keepText('空的.txt', '');
    await _show(tester, guest, system: guestsFiles);
    await makeRoom(tester, communities: [reading, family]);
    await findCommunityPicture(tester, name: hiking, color: green);
    await enterCommunity(tester, name: reading, mode: JoinMode.approval);
    await keepGroupFile(tester, name: list);
    expect(guestsFiles.keptText, books);
    await _show(tester, guest, system: guestsFiles);
    await enterCommunity(tester, name: family, mode: JoinMode.invite);
    await findPicture(tester, from: nameless, color: blue);
    await keepPicture(tester);
    expect(guestsFiles.photo, original);

    await forwardPicture(tester, community: hiking, channel: 'general');
    await reportCommunity(
      tester,
      reason: ReportReason.harassment,
      comment: '没有问过我就发了',
      withPicture: true,
      to: const [OperatorKind.ownServer, OperatorKind.communityServer],
    );

    await _show(tester, owner);
    await enterCommunity(tester, name: hiking, mode: JoinMode.open);
    await findPicture(tester, from: '小本', color: blue);

    // The owner deletes it there, takes the first one back, and deletes the
    // file. The guest had all of them on the phone.
    await deletePicture(tester);
    await _show(tester, owner);
    await enterCommunity(tester, name: family, mode: JoinMode.invite);
    await takePictureBack(tester);
    await _show(tester, owner);
    await enterCommunity(tester, name: reading, mode: JoinMode.approval);
    await deleteGroupFile(tester, name: list);

    await _show(tester, guest);
    await enterCommunity(tester, name: hiking, mode: JoinMode.open);
    await findTakenBack(tester, line: '管理员删除了你的一条消息');
    await _show(tester, guest);
    await enterCommunity(tester, name: family, mode: JoinMode.invite);
    await findTakenBack(tester, line: '$nameless 撤回了一条消息');
    await _show(tester, guest);
    await enterCommunity(tester, name: reading, mode: JoinMode.approval);
    await findNoGroupFile(tester);

    // The guest asks the owner for a private chat with the account ID, first
    // with a note that was not finished, and then with the link.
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

    await copyAccountLink(tester);
    await _show(tester, guest);
    await askForChat(tester, note: note, byLink: true);
    await _show(tester, owner);
    await acceptRequest(tester, name: '小本', note: note);

    // They write to each other, from phone to phone.
    const reply = '去，几点出发？';
    const mistake = '这条写错了';
    await _show(tester, guest);
    await enterChat(tester);
    final invitation = await writeMessageBy(
      tester,
      path: MessagePath.direct,
      texts: const ['周六去爬山吗？', '爬完一起吃饭', '下雨就改天', '去不去都说一声'],
    );
    await findMarks(tester, invitation, ['已送达']);

    await _show(tester, owner);
    await enterChat(tester);
    await answerMessage(tester, to: invitation, text: reply);
    await writeMessage(tester, mistake);
    await findMarks(tester, mistake, ['已送达']);
    await takeMessageBack(tester, mistake);

    // A picture goes the same way, until the guest takes it back.
    const yellow = Color(0xffc9a227);
    guestsFiles.picture = await plainPicture(
      tester,
      yellow,
      width: 1200,
      height: 400,
    );
    await _show(tester, guest, system: guestsFiles);
    await enterChat(tester);
    await findAnswer(tester, to: invitation, text: reply);
    await findTakenBack(tester, line: '对方撤回了一条消息');
    await sendPicture(tester, marks: const ['直连', '已送达']);
    await _show(tester, owner, system: ownersFiles);
    await enterChat(tester);
    await findPicture(tester, color: yellow);
    await keepPicture(tester);
    final sent = ownersFiles.photo!;
    final shown = await tester.runAsync(() => PictureData.of(sent));
    expect(shown!.size, const Size(1200, 400));
    expect(shown.at(600, 200), isSameColorAs(yellow, threshold: 0.03));
    await _show(tester, guest, system: guestsFiles);
    await enterChat(tester);
    await takePictureBack(tester);

    // Then through a relay, which the owner does not learn the address from.
    await hideAddress(tester);
    final relayed = await writeMessageBy(
      tester,
      path: MessagePath.relayed,
      texts: const ['八点，在南门见', '穿好走路的鞋', '早饭吃了再来', '到了打个招呼'],
    );
    await findMarks(tester, relayed, ['已送达']);

    // While the phone of the owner is off, the servers keep a message, and
    // the picture.
    const kept = '记得带水';
    owner.setNetwork(network: NetworkKind.none);
    await writeMessage(tester, kept);
    await findMarks(tester, kept, ['经服务器', '已发出']);
    await sendPicture(tester, marks: const ['经服务器', '已发出']);
    owner.setNetwork(network: NetworkKind.wifi);
    await findMarks(tester, kept, ['已送达']);
    ownersFiles.photo = null;
    await _show(tester, owner, system: ownersFiles);
    await enterChat(tester);
    await findMessage(tester, relayed);
    await findMessage(tester, kept);
    await findPicture(tester, color: yellow);
    await keepPicture(tester);
    expect(ownersFiles.photo, sent);

    // The owner reports both messages to the operators of the two servers,
    // which held only the second one.
    await reportMessages(
      tester,
      held: kept,
      unheld: relayed,
      reason: ReportReason.harassment,
      comment: '一直来催我',
    );

    // The owner keeps a backup file and reads the chat in it, then once more
    // after logging out. They can still write down whom to find again.
    Future<void> read() =>
        readChat(tester, name: '小本', messages: [relayed, kept]);
    await _show(tester, owner, system: ownersFiles);
    await backUp(tester, read: read);
    // In between nothing is left on the phone, and the file brings everything
    // back: the chat goes on, and nobody asks the guest whether it is still the
    // same person. Left out on the emulator, which takes long enough without
    // it.
    if (!Platform.isAndroid) {
      final address = _addressOf('owner$now');
      await comeBackWithBackup(
        tester,
        address: address,
        code: () => codeFromMail(address, number: 2),
      );
      const later = '手机没了，还好有备份';
      await enterChat(tester);
      await findMessage(tester, relayed);
      await findMessage(tester, kept);
      await writeMessage(tester, later);
      await _show(tester, guest);
      await enterChat(tester);
      await findMessage(tester, later);
      await _show(tester, owner, system: ownersFiles);
    }
    await backUpAfterLogOut(tester, read: read);
    await writeContacts(tester, contacts: 1, communities: 3);
    const website = 'https://${UsirConstants.websiteDomain}';
    for (final found in [
      '小本\n$website/u#@',
      for (final name in [hiking, reading, family])
        '$name\n$website/c#$devServer/',
    ]) {
      expect(ownersFiles.keptText, contains(found));
    }

    // The guest reports the first community, which the directory has as well.
    await _show(tester, guest);
    await enterCommunity(tester, name: hiking, mode: JoinMode.open);
    await reportCommunity(
      tester,
      reason: ReportReason.scam,
      comment: '说好免费，去了要交钱',
      to: const [
        OperatorKind.ownServer,
        OperatorKind.communityServer,
        OperatorKind.directory,
      ],
    );
  });
}

/// Shows the app of the one with [core], from the tabs on. The phone does
/// [system] for it.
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

/// Starts the app of somebody new, who signs up on [server].
Future<UsirApp> _signUp(WidgetTester tester, String who, String server) async {
  await tester.pumpWidget(const SizedBox());
  final core = (await tester.runAsync(_open))!;
  final address = _addressOf(who);
  await emailSignUp(
    tester,
    core,
    server: server,
    address: address,
    code: () => codeFromMail(address),
  );
  return core;
}

String _addressOf(String who) => '$who@example.org';

/// Opens the core library on a directory of its own, as on a phone of its own.
Future<UsirApp> _open() async {
  final dir = await _newDirectory();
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

/// A directory that goes away with the test.
Future<Directory> _newDirectory() async {
  final dir = await Directory.systemTemp.createTemp('usir-communities-test-');
  addTearDown(() => dir.delete(recursive: true));
  return dir;
}
