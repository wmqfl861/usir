// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/communities.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/list_changes.dart';

/// Checks [apply] with the four changes that the list's own type makes.
void _checks<T, D>(
  String name,
  void Function(List<T> items, D change) apply, {
  required List<T> samples,
  required D Function(List<T> items) reset,
  required D Function(int index, T item) insert,
  required D Function(int index, T item) update,
  required D Function(int index) remove,
}) => test(name, () {
  final [a, b, c] = samples;
  final items = <T>[c];
  final given = [a, b];
  apply(items, reset(given));
  expect(items, [a, b]);
  apply(items, insert(1, c));
  expect(items, [a, c, b]);
  apply(items, insert(3, a));
  expect(items, [a, c, b, a]);
  apply(items, update(1, b));
  expect(items, [a, b, b, a]);
  apply(items, remove(3));
  expect(items, [a, b, b]);
  // The core's own list stays as it is.
  expect(given, [a, b]);
});

void main() {
  final hiking = demoCommunities().first;

  _checks(
    'chats',
    applyChatChange,
    samples: demoChats().take(3).toList(),
    reset: (items) => ChatListDiff.reset(items: items),
    insert: (index, item) => ChatListDiff.insert(index: index, item: item),
    update: (index, item) => ChatListDiff.update(index: index, item: item),
    remove: (index) => ChatListDiff.remove(index: index),
  );
  _checks(
    'communities',
    applyCommunityChange,
    samples: [for (final c in demoCommunities().take(3)) c.current],
    reset: (items) => CommunityListDiff.reset(items: items),
    insert: (index, item) => CommunityListDiff.insert(index: index, item: item),
    update: (index, item) => CommunityListDiff.update(index: index, item: item),
    remove: (index) => CommunityListDiff.remove(index: index),
  );
  _checks(
    'members',
    applyMemberChange,
    samples: hiking.memberList.take(3).toList(),
    reset: (items) => MemberListDiff.reset(items: items),
    insert: (index, item) => MemberListDiff.insert(index: index, item: item),
    update: (index, item) => MemberListDiff.update(index: index, item: item),
    remove: (index) => MemberListDiff.remove(index: index),
  );
  _checks(
    'applications',
    applyApplicationChange,
    samples: const [
      JoinApplication(userId: 'a'),
      JoinApplication(userId: 'b'),
      JoinApplication(userId: 'c'),
    ],
    reset: (items) => ApplicationListDiff.reset(items: items),
    insert: (index, item) =>
        ApplicationListDiff.insert(index: index, item: item),
    update: (index, item) =>
        ApplicationListDiff.update(index: index, item: item),
    remove: (index) => ApplicationListDiff.remove(index: index),
  );
  _checks(
    'waiting members',
    applyWaitingChange,
    samples: [
      for (final id in ['a', 'b', 'c'])
        WaitingMember(
          userId: id,
          sinceMs: 0,
          channels: const [],
          continuedHere: false,
          identityChanged: false,
        ),
    ],
    reset: (items) => WaitingListDiff.reset(items: items),
    insert: (index, item) => WaitingListDiff.insert(index: index, item: item),
    update: (index, item) => WaitingListDiff.update(index: index, item: item),
    remove: (index) => WaitingListDiff.remove(index: index),
  );
  _checks(
    'banned accounts',
    applyBannedChange,
    samples: const [
      BannedAccount(userId: 'a'),
      BannedAccount(userId: 'b'),
      BannedAccount(userId: 'c'),
    ],
    reset: (items) => BannedListDiff.reset(items: items),
    insert: (index, item) => BannedListDiff.insert(index: index, item: item),
    update: (index, item) => BannedListDiff.update(index: index, item: item),
    remove: (index) => BannedListDiff.remove(index: index),
  );
  _checks(
    'group files',
    applyGroupFileChange,
    samples: [
      for (final id in ['a', 'b', 'c'])
        MessageView(
          messageId: id,
          outgoing: false,
          sentAtMs: 0,
          content: const MessageContent.file(
            file: AttachmentInfo(state: AttachmentState.remote()),
          ),
          mentionsMe: false,
          actions: const [],
        ),
    ],
    reset: (items) => GroupFileListDiff.reset(items: items),
    insert: (index, item) => GroupFileListDiff.insert(index: index, item: item),
    update: (index, item) => GroupFileListDiff.update(index: index, item: item),
    remove: (index) => GroupFileListDiff.remove(index: index),
  );
  _checks(
    'received reports',
    applyReceivedReportChange,
    samples: [
      for (final id in ['a', 'b', 'c'])
        ReceivedReport(
          reportId: id,
          reporter: const ReportPerson(handle: 'h'),
          unconfirmed: false,
          reason: ReportReason.spam,
          sentAtMs: 0,
          receivedAtMs: 0,
          done: false,
        ),
    ],
    reset: (items) => ReceivedReportListDiff.reset(items: items),
    insert: (index, item) =>
        ReceivedReportListDiff.insert(index: index, item: item),
    update: (index, item) =>
        ReceivedReportListDiff.update(index: index, item: item),
    remove: (index) => ReceivedReportListDiff.remove(index: index),
  );
}
