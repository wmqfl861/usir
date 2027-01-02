// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/list_changes.dart';
import '../../shell/core_scope.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import 'l10n/messages_localizations.dart';

/// How long the user waits for the lists of members. They are on the phone,
/// but for a moment after the app has started.
const _patience = Duration(seconds: 2);

/// What to tell the user before they block the account [user], if they run a
/// community that it is in, as the owner or as an admin: they will not see
/// any more what it says there. Null if they run none of its communities.
///
/// [user] is null where this phone must not know it, as of an ordinary member
/// of a community. Then the text says "if".
Future<String?> managedCommunitiesText(
  BuildContext context,
  String? user,
) async {
  final texts = MessagesLocalizations.of(context);
  final List<CommunityView> theirs;
  try {
    final found = _managedWith(CoreScope.of(context), user);
    theirs = await found.timeout(_patience);
  } on TimeoutException {
    return texts.messagesBlockManagedPerhaps;
  } on _Unknown {
    return texts.messagesBlockManagedPerhaps;
  } on UsirError {
    return texts.messagesBlockManagedPerhaps;
  }
  if (!context.mounted) return null;
  return switch (theirs) {
    [] => null,
    [final one] => texts.messagesBlockManaged(communityName(context, one.name)),
    _ => texts.messagesBlockManagedMany(theirs.length),
  };
}

/// The communities that the user runs and that [user] is in.
Future<List<CommunityView>> _managedWith(UsirApp core, String? user) async {
  final communities = await _list(
    core.communities().communityList(),
    applyCommunityChange,
  );
  final managed = [
    for (final it in communities)
      if (it.state is CommunityState_Member && it.role != CommunityRole.member)
        it,
  ];
  if (managed.isEmpty) return const [];
  if (user == null) throw const _Unknown();
  final has = await Future.wait([
    for (final it in managed) _hasMember(core, it.communityId, user),
  ]);
  return [
    for (final (at, it) in managed.indexed)
      if (has[at]) it,
  ];
}

Future<bool> _hasMember(UsirApp core, String id, String user) =>
    withCommunity(core, id, (community) async {
      final members = await _list(community.members(), applyMemberChange);
      // Whoever runs a community sees the accounts there.
      return members.any((member) => member.userId == user && !member.invited);
    });

/// What the list that [stream] gives is at first. Nobody waits until the core
/// library has heard that it need not send any more, for it may not answer
/// that.
Future<List<T>> _list<T, D>(
  Stream<List<D>> stream,
  void Function(List<T> items, D change) apply,
) {
  final first = Completer<List<T>>();
  final listening = stream.listen(
    (changes) {
      if (first.isCompleted) return;
      final items = <T>[];
      for (final change in changes) {
        apply(items, change);
      }
      first.complete(items);
    },
    onError: (Object error, StackTrace at) {
      if (!first.isCompleted) first.completeError(error, at);
    },
  );
  return first.future.whenComplete(() => unawaited(listening.cancel()));
}

/// This phone does not know whether somebody is in a community.
class _Unknown implements Exception {
  const _Unknown();
}
