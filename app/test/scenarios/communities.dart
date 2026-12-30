// SPDX-License-Identifier: AGPL-3.0-only

// How people meet in a community, one step of one of them at a time: make it,
// hand on its link or put it into the public directory, join or apply from
// there, let somebody in, invite somebody, give it a picture, share a file in
// it and delete it, find out why the operator deletes a message there, closes
// it or removes it from the directory. Run against the mock core (test/) and
// on real servers (integration_test/).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/communities/community_row.dart';
import 'package:usir_app/features/communities/deletion_page.dart';
import 'package:usir_app/features/communities/file_row.dart';
import 'package:usir_app/features/community_admin/closing_page.dart';
import 'package:usir_app/features/community_admin/listing_page.dart';
import 'package:usir_app/features/directory/card_row.dart';
import 'package:usir_app/features/directory/categories.dart';
import 'package:usir_app/features/reports/report_texts.dart';

import '../support/core_harness.dart';
import '../support/pictures.dart';

/// What stands for a member who has given themselves no name.
const nameless = '没有名字的成员';

/// Makes a community that people get into by [mode], from the tabs on, and
/// ends up in it.
Future<void> makeCommunity(
  WidgetTester tester, {
  required String name,
  required JoinMode mode,
}) async {
  await _tap(tester, 'tab.communities');
  await _tap(tester, 'communities.create');
  await _type(tester, 'create.name', name);
  await _tap(tester, 'create.next');
  await _tap(tester, 'create.mode.${mode.name}');
  await _tap(tester, 'create.next');
  await _tapFurtherDown(tester, 'create.now', on: '聊天消息保留多久？');
  await _isInside(tester, name, mode);
}

/// Has applicants to the community that is open answer [question].
Future<void> askApplicants(
  WidgetTester tester, {
  required String question,
}) async {
  await _tap(tester, 'channels.profile');
  await _tap(tester, 'profile.manage');
  await _tapFurtherDown(tester, 'manage.question', on: '收到的举报');
  await _type(tester, 'question.field', question);
  await _tap(tester, 'setting.save');
  // Its row in the settings.
  await pumpUntilFound(tester, find.text(question));
  await _backToChannels(tester);
}

/// Puts the link of the community that is open on the clipboard.
Future<void> copyCommunityLink(WidgetTester tester) async {
  await _tap(tester, 'channels.profile');
  await _tap(tester, 'profile.code');
  await _tapFurtherDown(tester, 'community.copyLink', on: '社群的二维码');
  await _backToChannels(tester);
}

/// Puts the community that is open into the public directory, under
/// [interest] and with [tag], and waits until the directory has it.
Future<void> listCommunity(
  WidgetTester tester, {
  required String interest,
  required String tag,
}) async {
  await _openListing(tester);
  await tapWhenFound(tester, find.widgetWithText(DirectoryChip, interest));
  await _listWith(tester, tag, '目录收下了');
  await _backToChannels(tester);
}

Future<void> _openListing(WidgetTester tester) async {
  await _tap(tester, 'channels.profile');
  await _tap(tester, 'profile.manage');
  await _tapFurtherDown(tester, 'manage.listing', on: '收到的举报');
}

/// Lists the community with [tag] as well, and waits until the page says
/// [answer].
Future<void> _listWith(WidgetTester tester, String tag, String answer) async {
  await _type(tester, 'listing.field', tag);
  await scrollTo(tester, find.byKey(const Key('setting.list')));
  await _tap(tester, 'setting.list');
  // The app asks for the answer now and then, and the directory looks at the
  // community first, which takes some seconds.
  final answered = find.text(answer);
  for (var seconds = 0; answered.evaluate().isEmpty; seconds++) {
    expect(seconds, lessThan(60), reason: 'the directory has not answered');
    await tester.pump(const Duration(seconds: 1));
  }
}

/// Finds the community [name], which anybody can join, in the public
/// directory, from the tabs on, joins it and ends up in it.
Future<void> joinFromDirectory(
  WidgetTester tester, {
  required String name,
}) async {
  await _tap(tester, 'tab.communities');
  await _tap(tester, 'communities.search');
  await _type(tester, 'directory.field', name);
  await _tap(tester, 'directory.search');
  await tapWhenFound(tester, find.widgetWithText(DirectoryCardRow, name));
  await _tap(tester, 'preview.enter');
  await _isInside(tester, name, JoinMode.open);
}

/// Joins the community of the link on the clipboard, from the tabs on, and
/// ends up in it. The app asks before it gets in touch with a server that is
/// not the one of the account ([asksFirst]).
Future<void> joinByLink(
  WidgetTester tester, {
  required String name,
  required bool asksFirst,
}) async {
  await _previewByLink(tester, name, JoinMode.open, asksFirst: asksFirst);
  await _tap(tester, 'preview.enter');
  await _isInside(tester, name, JoinMode.open);
}

/// Applies with [answer] to the community of the link on the clipboard, which
/// asks [question], from the tabs on, and goes back to them.
Future<void> applyByLink(
  WidgetTester tester, {
  required String name,
  required String question,
  required String answer,
  required bool asksFirst,
}) async {
  await _previewByLink(tester, name, JoinMode.approval, asksFirst: asksFirst);
  expect(find.text(question), findsOneWidget);
  await _type(tester, 'preview.answer', answer);
  await _tap(tester, 'preview.enter');
  await pumpUntilFound(tester, find.byKey(const Key('outside.withdraw')));
  expect(find.text('已申请，等管理员审核'), findsOneWidget);
  await _back(tester);
}

/// Lets the only applicant, who gave [answer], into the community [name],
/// from the tabs on.
Future<void> approveApplicant(
  WidgetTester tester, {
  required String name,
  required String answer,
}) async {
  await _open(tester, name);
  await _tap(tester, 'channels.profile');
  await _tap(tester, 'profile.manage');
  await _tap(tester, 'manage.applications');
  await pumpUntilFound(tester, find.text(answer));
  await tapWhenFound(
    tester,
    find.byWidgetPredicate(
      (widget) => switch (widget.key) {
        ValueKey<String>(:final value) => value.startsWith('approve.'),
        _ => false,
      },
    ),
  );
  await pumpUntilFound(tester, find.text('已同意，邀请都发出去了。'));
}

/// Invites the one whose link is on the clipboard into the community [name],
/// from the tabs on. They are on another server, so the app asks before it
/// gets in touch with that, and then says who they are.
Future<void> inviteByLink(WidgetTester tester, {required String name}) async {
  await _open(tester, name);
  await _tap(tester, 'channels.profile');
  await _tap(tester, 'profile.manage');
  await _tap(tester, 'manage.invite');
  await _tap(tester, 'invite.paste');
  await _tap(tester, 'person.goOn');
  await pumpUntilFound(tester, find.text('没有发现问题'));
  await _tap(tester, 'invite.send');
  await pumpUntilFound(tester, find.text('邀请发出去了，等对方接受。'));
}

/// Accepts the invitation to the community [name], which people get into by
/// [mode], from the tabs on, and ends up in it.
Future<void> acceptInvitation(
  WidgetTester tester, {
  required String name,
  required JoinMode mode,
}) async {
  await _open(tester, name);
  await _tap(tester, 'outside.accept');
  await _isInside(tester, name, mode);
}

/// Opens the community [name] from the tabs on: an admin has let the user in.
Future<void> enterCommunity(
  WidgetTester tester, {
  required String name,
  required JoinMode mode,
}) async {
  await _open(tester, name);
  await _isInside(tester, name, mode);
}

/// Has the others in the community that is open see [nickname].
Future<void> takeNickname(
  WidgetTester tester, {
  required String nickname,
}) async {
  await _tap(tester, 'channels.profile');
  await _tap(tester, 'community.nickname');
  await _type(tester, 'nickname.field', nickname);
  await _tap(tester, 'nickname.save');
  await pumpUntilFound(tester, find.text(nickname));
  await _backToChannels(tester);
}

/// Finds the community [name] in the list, from the tabs on, with this many
/// messages that the user has not read.
Future<void> findUnread(
  WidgetTester tester, {
  required String name,
  required int count,
}) async {
  await _tap(tester, 'tab.communities');
  await pumpUntilFound(
    tester,
    find.descendant(
      of: find.widgetWithText(CommunityRow, name),
      matching: find.widgetWithText(CountBadge, '$count'),
    ),
  );
}

/// Finds [nickname] among the members of the community that is open.
Future<void> findMember(WidgetTester tester, {required String nickname}) async {
  await _tap(tester, 'channels.profile');
  await _tap(tester, 'profile.members');
  await pumpUntilFound(tester, find.text(nickname));
  await _backToChannels(tester);
}

/// Has the community that is open, whose owner is the user, show the picture
/// that they choose on their phone.
Future<void> changeCommunityPicture(WidgetTester tester) async {
  await _tap(tester, 'channels.profile');
  await _tap(tester, 'profile.manage');
  await _tapFurtherDown(tester, 'manage.profile', on: '收到的举报');
  await _tap(tester, 'picture.change');
  await _tap(tester, 'picture.use');
  await pumpUntilFound(tester, find.text('头像换好了'));
  await _backToChannels(tester);
}

/// Finds the community [name] in the list, from the tabs on, with a picture
/// that has this [color] in its middle.
Future<void> findCommunityPicture(
  WidgetTester tester, {
  required String name,
  required Color color,
}) async {
  await _tap(tester, 'tab.communities');
  final row = find.widgetWithText(CommunityRow, name);
  await seePicture(tester, on: row, color: color);
}

/// Uploads the file [name], which the user chooses on their phone, to the
/// group files of the community that is open, and waits until it is there.
Future<void> uploadGroupFile(
  WidgetTester tester, {
  required String name,
}) async {
  await _tap(tester, 'channel.files');
  await _tap(tester, 'files.upload');
  // What is still on its way can only be stopped.
  await pumpUntilFound(tester, _ofGroupFile(name, 'file.open'));
}

/// Downloads [name] from the group files of the community that is open, and
/// keeps a copy of it on the phone.
Future<void> keepGroupFile(WidgetTester tester, {required String name}) async {
  await _tap(tester, 'channel.files');
  await tapWhenFound(tester, _ofGroupFile(name, 'file.download'));
  await pumpUntilFound(tester, _ofGroupFile(name, 'file.open'));
  await tapWhenFound(tester, find.text(name));
  await tapWhenFound(tester, find.text('另存到手机'));
  await pumpUntilFound(tester, find.text('已经另存到手机'));
}

/// Deletes [name], the only one of the group files of the community that is
/// open, for everybody.
Future<void> deleteGroupFile(
  WidgetTester tester, {
  required String name,
}) async {
  await _tap(tester, 'channel.files');
  await tapWhenFound(tester, find.text(name));
  await tapWhenFound(tester, find.text('删除'));
  await _tap(tester, 'dialog.confirm');
  await pumpUntilFound(tester, _noGroupFile);
}

/// Waits until there is no group file any more in the community that is open.
Future<void> findNoGroupFile(WidgetTester tester) async {
  await _tap(tester, 'channel.files');
  await pumpUntilFound(tester, _noGroupFile);
}

final _noGroupFile = find.text('还没有群文件');

/// The button [key] beside the group file [name].
Finder _ofGroupFile(String name, String key) => find.descendant(
  of: find.widgetWithText(FileRow, name),
  matching: find.byKey(Key(key)),
);

/// Reads why the operator of its server deleted the only message of the user in
/// the channel that is open: for [reason], with the words [message]. Goes back
/// to the channel.
Future<void> readWhyDeleted(
  WidgetTester tester, {
  required ReportReason reason,
  required String message,
}) async {
  await tapWhenFound(tester, find.text('服务器运营者删除了你的一条消息，点这里看为什么'));
  await pumpUntilFound(tester, find.text(message));
  final page = tester.element(find.byType(DeletionPage));
  expect(find.text(reason.label(page)), findsOneWidget);
  expect(find.text('可以申诉'), findsOneWidget);
  await _back(tester);
}

/// Reads why the operator of its server is closing the community that is open,
/// whose owner is the user: for [reason], with the words [message]. Stays on
/// the page that says so.
Future<void> readWhyClosing(
  WidgetTester tester, {
  required ReportReason reason,
  required String message,
}) async {
  await _tap(tester, 'channels.closing');
  await pumpUntilFound(tester, find.text(message));
  final page = tester.element(find.byType(ClosingPage));
  expect(find.text(reason.label(page)), findsOneWidget);
  expect(find.text('可以申诉'), findsOneWidget);
}

/// Learns there that the operator has taken it back, and goes back to the
/// tabs.
Future<void> learnThatItStays(WidgetTester tester) async {
  await pumpUntilFound(tester, find.text('不再关闭了'));
  await _backToChannels(tester);
  expect(find.byKey(const Key('channels.closing')), findsNothing);
  await _back(tester);
}

/// Lists the community that is open with [tag] as well, after the operator of
/// the directory has removed it, and reads there why they did.
Future<void> readWhyRemoved(
  WidgetTester tester, {
  required String tag,
  required ReportReason reason,
  required String message,
}) async {
  await _openListing(tester);
  await _listWith(tester, tag, message);
  expect(find.text('目录不收这个社群'), findsOneWidget);
  final page = tester.element(find.byType(ListingPage));
  expect(find.text(reason.label(page)), findsOneWidget);
  await _backToChannels(tester);
  await _back(tester);
}

/// Dissolves the community that is open, whose owner is the user, and goes back
/// to the tabs.
Future<void> dissolveCommunity(WidgetTester tester) async {
  await _tap(tester, 'channels.profile');
  await _tap(tester, 'profile.manage');
  await _tapFurtherDown(tester, 'manage.dissolve', on: '收到的举报');
  await _tap(tester, 'dissolve.know');
  await _tap(tester, 'setting.dissolve');
  await pumpUntilFound(tester, find.textContaining('频道都已经关闭'));
  await _back(tester);
}

Future<void> _previewByLink(
  WidgetTester tester,
  String name,
  JoinMode mode, {
  required bool asksFirst,
}) async {
  await _tap(tester, 'tab.communities');
  await _tap(tester, 'scan.open');
  await _tap(tester, 'scan.paste');
  if (asksFirst) {
    await pumpUntilFound(tester, find.byKey(const Key('preview.goOn')));
    expect(find.text(name), findsNothing);
    await _tap(tester, 'preview.goOn');
  }
  await pumpUntilFound(tester, find.byKey(const Key('preview.enter')));
  expect(find.text(name), findsOneWidget);
  expect(find.textContaining(_mark(mode)), findsOneWidget);
}

Future<void> _open(WidgetTester tester, String name) async {
  await _tap(tester, 'tab.communities');
  await tapWhenFound(tester, find.text(name));
}

Future<void> _isInside(WidgetTester tester, String name, JoinMode mode) async {
  await pumpUntilFound(tester, find.byKey(const Key('channels.profile')));
  await tester.pumpAndSettle();
  expect(find.text(name), findsOneWidget);
  expect(find.textContaining(_mark(mode)), findsOneWidget);
}

/// How a community that people get into by [mode] is marked everywhere.
String _mark(JoinMode mode) => mode == JoinMode.open ? '任何人可加入，内容不加密' : '端到端加密';

Future<void> _tap(WidgetTester tester, String key) =>
    tapWhenFound(tester, find.byKey(Key(key)));

/// Types [text] and closes the keyboard: that of a slow phone may come up any
/// time later, and takes away the room for what is at the end of the page.
Future<void> _type(WidgetTester tester, String key, String text) async {
  await typeWhenFound(tester, find.byKey(Key(key)), text);
  FocusManager.instance.primaryFocus?.unfocus();
  await tester.pump();
}

/// Taps what is at the end of a long page, which builds it only once that
/// comes near; [on] is a text at its beginning.
Future<void> _tapFurtherDown(
  WidgetTester tester,
  String key, {
  required String on,
}) async {
  await pumpUntilFound(tester, find.text(on));
  await scrollTo(tester, find.byKey(Key(key)));
  await _tap(tester, key);
}

Future<void> _back(WidgetTester tester) async {
  await tapWhenFound(tester, find.byType(BackButton));
  await tester.pumpAndSettle();
}

/// Goes back from the pages about a community to its channels.
Future<void> _backToChannels(WidgetTester tester) async {
  // While the page on top slides in, the channels show below it.
  await tester.pumpAndSettle();
  while (find.byKey(const Key('channels.profile')).evaluate().isEmpty) {
    await _back(tester);
  }
}
