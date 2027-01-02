// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../generated/usir_error_codes.g.dart';
import '../common/common.dart';
import '../conversation/message_texts.dart';
import '../messages/l10n/messages_localizations.dart';
import 'l10n/communities_localizations.dart';

/// The name of a community to show, or words that stand for it.
String communityName(BuildContext context, String? name) =>
    nameLine(name) ?? CommunitiesLocalizations.of(context).communitiesNameless;

/// The name of a channel to show, or words that stand for it.
String channelName(BuildContext context, String name) =>
    nameLine(name) ??
    CommunitiesLocalizations.of(context).communitiesChannelNameless;

/// The nickname of a member to show, or words that stand for it, the same as
/// beside their messages.
String memberName(BuildContext context, String? name) =>
    nameOfSender(context, name, inChannel: true);

/// The name of who invited the user to show, or words that stand for it.
/// They chose it themselves.
String inviterName(BuildContext context, CommunityInviter inviter) =>
    nameLine(inviter.displayName) ??
    MessagesLocalizations.of(context).messagesNameless;

/// The warning that accounts are in channels of [community] without being in
/// the community. It names the first of them where the user sees account IDs.
({String title, String text})? outsidersWarning(
  BuildContext context,
  CommunityView community,
) {
  const most = 10;
  final hints = community.hints.whereType<CommunityHint_Outsiders>();
  final accounts = hints.firstOrNull?.userIds;
  if (accounts == null) return null;
  final texts = CommunitiesLocalizations.of(context);
  final more = accounts.length - most;
  final named = [
    for (final account in accounts.take(most)) ?nameLine(account, length: 255),
    if (more > 0) texts.communitiesOutsidersMore(more),
  ];
  return (
    title: texts.communitiesOutsiders,
    text: [
      texts.communitiesOutsidersText(accounts.isEmpty ? 'no' : 'yes'),
      if (named.isNotEmpty) named.join('\n'),
    ].join('\n\n'),
  );
}

/// [text], or its first [length] characters when it is longer.
String cutTo(int length, String text) {
  final characters = text.characters;
  return characters.length <= length ? text : '${characters.take(length - 1)}…';
}

/// Whether [text], without the white space around it, has more than [max]
/// characters. The core library counts them the same way.
bool isTooLong(String text, int max) => text.trim().runes.length > max;

/// What a field says while [text] is too long for it.
String? tooLongText(BuildContext context, String text, int max) =>
    isTooLong(text, max)
    ? CommunitiesLocalizations.of(context).communitiesTooLong(max)
    : null;

/// How the app shows how people join a community.
extension JoinModeTexts on JoinMode {
  /// Its name.
  String label(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return switch (this) {
      JoinMode.open => texts.communitiesModeOpen,
      JoinMode.approval => texts.communitiesModeApproval,
      JoinMode.invite => texts.communitiesModeInvite,
    };
  }

  /// What everybody has to know about such a community, in a few words.
  String mark(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return this == JoinMode.open
        ? texts.communitiesOpenMark
        : texts.communitiesEncrypted;
  }

  /// What it means for those who join.
  String text(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return switch (this) {
      JoinMode.open => texts.communitiesModeOpenText,
      JoinMode.approval => texts.communitiesModeApprovalText,
      JoinMode.invite => texts.communitiesModeInviteText,
    };
  }

  /// The picture of [mark].
  IconData get icon =>
      this == JoinMode.open ? Icons.public : Icons.lock_outline;
}

/// What the phone has of a community.
extension ContentOfCommunity on CommunityView {
  /// Whether the user got into it at some time, so that there can be
  /// messages: the phone knows the channels only from inside.
  bool get wasIn => channels.isNotEmpty;
}

/// Where the user is with [community], in a few words; nothing for a member.
String? stateText(BuildContext context, CommunityView community) {
  final texts = CommunitiesLocalizations.of(context);
  return switch (community.state) {
    CommunityState_Member() => null,
    CommunityState_Invited() => texts.communitiesInvited,
    CommunityState_Applied() => texts.communitiesApplied,
    CommunityState_Rejected() => texts.communitiesRejected,
    CommunityState_JoinUndone() => texts.communitiesUndone,
    CommunityState_Left() =>
      community.wasIn ? texts.communitiesLeft : texts.communitiesNotJoined,
    CommunityState_Removed() => texts.communitiesRemoved,
    CommunityState_Blocked() => texts.communitiesBlocked,
    CommunityState_Banned() => texts.communitiesBanned,
    CommunityState_Dissolved() => texts.communitiesDissolved,
  };
}

/// The user's role in a community.
String roleText(BuildContext context, CommunityRole role) {
  final texts = CommunitiesLocalizations.of(context);
  return switch (role) {
    CommunityRole.owner => texts.communitiesOwnerLine,
    CommunityRole.admin => texts.communitiesAdminLine,
    CommunityRole.member => texts.communitiesMemberLine,
  };
}

/// Which limit of a server keeps the user out of a community, and that there
/// can be at most [max], if the server says so.
String limitText(BuildContext context, JoinLimit limit, int? max) {
  final texts = CommunitiesLocalizations.of(context);
  return switch ((limit, max)) {
    (JoinLimit.members, null) => texts.communitiesLimitMembers,
    (JoinLimit.members, final max?) => texts.communitiesLimitMembersMax(max),
    (JoinLimit.joinedCommunities, null) => texts.communitiesLimitJoined,
    (JoinLimit.joinedCommunities, final max?) =>
      texts.communitiesLimitJoinedMax(max),
  };
}

/// How many announcements can be pinned (`Community.pinnedAnnouncements`).
const _mostPinned = 10;

/// Why something with a community did not work.
String communityErrorText(BuildContext context, UsirError error) {
  final texts = CommunitiesLocalizations.of(context);
  return switch (error.code) {
    UsirErrorCodes.communityNotFound => texts.communitiesErrorNotFound,
    UsirErrorCodes.communityDissolved => texts.communitiesErrorDissolved,
    UsirErrorCodes.communityRemoteUnreachable =>
      texts.communitiesErrorUnreachable,
    UsirErrorCodes.governanceServerBlocked =>
      texts.communitiesErrorServerBlocked,
    UsirErrorCodes.governanceCommunityBlocked => texts.communitiesErrorBlocked,
    UsirErrorCodes.communityLimitExceeded => switch (error.params?.limit) {
      'members' => limitText(context, JoinLimit.members, error.params?.max),
      'joined_communities' => limitText(
        context,
        JoinLimit.joinedCommunities,
        error.params?.max,
      ),
      'owned_communities' => switch (error.params?.max) {
        null => texts.communitiesLimitOwned,
        final max => texts.communitiesLimitOwnedMax(max),
      },
      _ => texts.communitiesLimitUnknown,
    },
    'USIR_COMMUNITY_TOO_MANY_PINNED' => texts.communitiesErrorTooManyPinned(
      _mostPinned,
    ),
    'M_FORBIDDEN' => texts.communitiesErrorForbidden,
    _ => fileErrorText(context, error),
  };
}

/// Why something that a member does in a community did not work, or why a
/// message of theirs did not go.
String memberErrorText(BuildContext context, UsirError error) {
  final texts = CommunitiesLocalizations.of(context);
  return switch (error.code) {
    // The second is what the core library says before it sends anything, and
    // the third what the server says about a file.
    'M_FORBIDDEN' ||
    'USIR_MATRIX_OUTSIDE_COMMUNITY' ||
    UsirErrorCodes.mediaNotAllowed => texts.communitiesErrorNotAllowed,
    mayBeSentCode => texts.communitiesErrorMayBeSent,
    _ => communityErrorText(context, error),
  };
}
