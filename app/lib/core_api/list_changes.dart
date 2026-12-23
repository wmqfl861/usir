// SPDX-License-Identifier: AGPL-3.0-only

// How the app applies the changes of the lists that C1 streams
// (core/usir-ffi/src/api/mod.rs, "Streams"). Rust has no generic types in
// the bindings, so every list has a change type of its own with the same
// four variants, and one function here. `CoreList` (shell/core_values.dart)
// takes them.

import 'generated/api/chats.dart';
import 'generated/api/communities.dart';
import 'generated/api/community.dart';
import 'generated/api/conversation.dart';
import 'generated/api/reports.dart';

/// Applies a change of `ChatsApi.chatList`.
void applyChatChange(List<ChatSummary> items, ChatListDiff change) {
  switch (change) {
    case ChatListDiff_Reset(items: final all):
      _reset(items, all);
    case ChatListDiff_Insert(:final index, :final item):
      items.insert(index, item);
    case ChatListDiff_Update(:final index, :final item):
      items[index] = item;
    case ChatListDiff_Remove(:final index):
      items.removeAt(index);
  }
}

/// Applies a change of `CommunitiesApi.communityList`.
void applyCommunityChange(List<CommunityView> items, CommunityListDiff change) {
  switch (change) {
    case CommunityListDiff_Reset(items: final all):
      _reset(items, all);
    case CommunityListDiff_Insert(:final index, :final item):
      items.insert(index, item);
    case CommunityListDiff_Update(:final index, :final item):
      items[index] = item;
    case CommunityListDiff_Remove(:final index):
      items.removeAt(index);
  }
}

/// Applies a change of `Community.members`.
void applyMemberChange(List<MemberEntry> items, MemberListDiff change) {
  switch (change) {
    case MemberListDiff_Reset(items: final all):
      _reset(items, all);
    case MemberListDiff_Insert(:final index, :final item):
      items.insert(index, item);
    case MemberListDiff_Update(:final index, :final item):
      items[index] = item;
    case MemberListDiff_Remove(:final index):
      items.removeAt(index);
  }
}

/// Applies a change of `Community.applications`.
void applyApplicationChange(
  List<JoinApplication> items,
  ApplicationListDiff change,
) {
  switch (change) {
    case ApplicationListDiff_Reset(items: final all):
      _reset(items, all);
    case ApplicationListDiff_Insert(:final index, :final item):
      items.insert(index, item);
    case ApplicationListDiff_Update(:final index, :final item):
      items[index] = item;
    case ApplicationListDiff_Remove(:final index):
      items.removeAt(index);
  }
}

/// Applies a change of `Community.waiting`.
void applyWaitingChange(List<WaitingMember> items, WaitingListDiff change) {
  switch (change) {
    case WaitingListDiff_Reset(items: final all):
      _reset(items, all);
    case WaitingListDiff_Insert(:final index, :final item):
      items.insert(index, item);
    case WaitingListDiff_Update(:final index, :final item):
      items[index] = item;
    case WaitingListDiff_Remove(:final index):
      items.removeAt(index);
  }
}

/// Applies a change of `Community.banned`.
void applyBannedChange(List<BannedAccount> items, BannedListDiff change) {
  switch (change) {
    case BannedListDiff_Reset(items: final all):
      _reset(items, all);
    case BannedListDiff_Insert(:final index, :final item):
      items.insert(index, item);
    case BannedListDiff_Update(:final index, :final item):
      items[index] = item;
    case BannedListDiff_Remove(:final index):
      items.removeAt(index);
  }
}

/// Applies a change of `Community.groupFiles`.
void applyGroupFileChange(List<MessageView> items, GroupFileListDiff change) {
  switch (change) {
    case GroupFileListDiff_Reset(items: final all):
      _reset(items, all);
    case GroupFileListDiff_Insert(:final index, :final item):
      items.insert(index, item);
    case GroupFileListDiff_Update(:final index, :final item):
      items[index] = item;
    case GroupFileListDiff_Remove(:final index):
      items.removeAt(index);
  }
}

/// Applies a change of `Community.receivedReports`.
void applyReceivedReportChange(
  List<ReceivedReport> items,
  ReceivedReportListDiff change,
) {
  switch (change) {
    case ReceivedReportListDiff_Reset(items: final all):
      _reset(items, all);
    case ReceivedReportListDiff_Insert(:final index, :final item):
      items.insert(index, item);
    case ReceivedReportListDiff_Update(:final index, :final item):
      items[index] = item;
    case ReceivedReportListDiff_Remove(:final index):
      items.removeAt(index);
  }
}

/// Applies a change of `MessageWindow.items`.
void applyTimelineChange(List<TimelineItem> items, TimelineDiff change) {
  switch (change) {
    case TimelineDiff_Reset(items: final all):
      _reset(items, all);
    case TimelineDiff_Insert(:final index, :final item):
      items.insert(index, item);
    case TimelineDiff_Update(:final index, :final item):
      items[index] = item;
    case TimelineDiff_Remove(:final index):
      items.removeAt(index);
  }
}

void _reset<T>(List<T> items, List<T> all) {
  items
    ..clear()
    ..addAll(all);
}
