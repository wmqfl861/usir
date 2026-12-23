// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../generated/usir_error_codes.g.dart';
import '../common/common.dart';
import '../conversation/message_texts.dart';
import 'l10n/communities_localizations.dart';

/// The name of a community to show, or words that stand for it.
String communityName(BuildContext context, String? name) {
  final line = plainName(name);
  return line.isEmpty
      ? CommunitiesLocalizations.of(context).communitiesNameless
      : line;
}

/// The nickname of a member to show, or words that stand for it, the same as
/// beside their messages.
String memberName(BuildContext context, String? name) =>
    nameOfSender(context, plainName(name), inChannel: true);

/// A [name] that somebody else chose, as it goes on a page.
///
/// What comes with an invitation can be anything, as nobody checked it, so
/// this keeps to one line and to the length that the servers allow, and
/// drops the characters that turn around the text next to them.
String plainName(String? name) {
  final plain = (name ?? '').replaceAll(_turns, '').replaceAll(_spaces, ' ');
  return cutTo(64, plain.trim());
}

final _spaces = RegExp(r'\s+');
final _turns = RegExp('[\u202a-\u202e\u2066-\u2069]');

/// [text], or its first [length] characters when it is longer.
String cutTo(int length, String text) {
  final characters = text.characters;
  return characters.length <= length ? text : '${characters.take(length - 1)}…';
}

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

/// Where the user is with [community], in a few words; nothing for a member.
String? stateText(BuildContext context, CommunityView community) {
  final texts = CommunitiesLocalizations.of(context);
  return switch (community.state) {
    CommunityState_Member() => null,
    CommunityState_Invited() => texts.communitiesInvited,
    CommunityState_Applied() => texts.communitiesApplied,
    CommunityState_Rejected() => texts.communitiesRejected,
    CommunityState_JoinUndone() => texts.communitiesUndone,
    // The phone knows the channels of a community only from inside.
    CommunityState_Left() =>
      community.channels.isEmpty
          ? texts.communitiesNotJoined
          : texts.communitiesLeft,
    CommunityState_Removed() => texts.communitiesRemoved,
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
    'M_FORBIDDEN' => texts.communitiesErrorForbidden,
    _ => errorText(context, error),
  };
}

/// Why something that a member does in a community did not work.
String memberErrorText(BuildContext context, UsirError error) =>
    error.code == 'M_FORBIDDEN'
    ? CommunitiesLocalizations.of(context).communitiesErrorNotAllowed
    : communityErrorText(context, error);
