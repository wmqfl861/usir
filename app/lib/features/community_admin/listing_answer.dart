// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../generated/usir_constants.g.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/core_scope.dart';
import '../../shell/website.dart';
import '../common/common.dart';
import '../communities/community_value.dart';
import 'l10n/community_admin_localizations.dart';

/// What the directory makes of a community, for its owner, above [child].
///
/// A community is listed as soon as its server says so, but the directory
/// decides for itself, and later. The server gets to know, and nobody tells
/// the app: this asks when it appears and after each change, and goes on for
/// as long as something is still to come.
class ListingAnswer extends StatefulWidget {
  const ListingAnswer({
    super.key,
    required this.communityId,
    required this.serverName,
    required this.listing,
    required this.child,
  });

  /// The community, which belongs to the user.
  final String communityId;

  /// The server it is on.
  final String serverName;

  /// What it says in the directory now.
  final DirectoryListing? listing;

  /// What listing it does. It is not there while that is not to be had.
  final Widget child;

  /// How long it takes at first until this asks again. Each time after that
  /// it takes twice as long, but never longer than [longestPause].
  static const firstPause = Duration(seconds: 3);

  /// The longest time between two questions.
  static const longestPause = Duration(minutes: 1);

  @override
  State<ListingAnswer> createState() => _ListingAnswerState();
}

class _ListingAnswerState extends State<ListingAnswer>
    with AutomaticKeepAliveClientMixin {
  /// What the server said last; null while it has said nothing.
  ListingStatus? _status;

  /// Why it did not say anything the last time.
  UsirError? _error;

  Timer? _next;
  Duration _pause = ListingAnswer.firstPause;

  /// Counts the changes. What comes back from before one says nothing about
  /// what is there now.
  int _change = 0;
  bool _hasAsked = false;

  bool get _isListed => widget.listing?.listed ?? false;

  /// The answer comes while the user is at the end of the page.
  @override
  bool get wantKeepAlive => true;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_hasAsked) return;
    _hasAsked = true;
    _ask();
  }

  @override
  void didUpdateWidget(ListingAnswer oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (isSameListing(widget.listing, oldWidget.listing)) return;
    // The server needs a moment itself before it knows that the directory
    // has not answered this yet.
    _change++;
    _status = const ListingStatus(state: ListingState.waiting());
    _pause = ListingAnswer.firstPause;
    _askLater();
  }

  @override
  void dispose() {
    _next?.cancel();
    super.dispose();
  }

  void _askLater() {
    _next?.cancel();
    _next = Timer(_pause, _ask);
    final longer = _pause * 2;
    _pause = longer < ListingAnswer.longestPause
        ? longer
        : ListingAnswer.longestPause;
  }

  Future<void> _ask() async {
    final change = _change;
    ListingStatus? status;
    UsirError? error;
    try {
      status = await withCommunity(
        CoreScope.of(context),
        widget.communityId,
        (community) => community.listingStatus(),
      );
    } on UsirError catch (failed) {
      error = failed;
    }
    if (!mounted || change != _change) return;
    setState(() {
      // What it said before stays until it says something else.
      _status = status ?? _status;
      _error = error;
    });
    final isDecided = switch (status?.state) {
      ListingState_Taken() || ListingState_Refused() => true,
      // The server is about to notice that it is listed now.
      ListingState_NotListed() => !_isListed,
      ListingState_Waiting() ||
      ListingState_NoAnswer() ||
      ListingState_Unreachable() => false,
      null => !_passes(error!),
    };
    if (!isDecided) _askLater();
  }

  /// Whether the community does not get into the directory, however it is
  /// listed.
  bool get _isInVain =>
      _error?.code == UsirErrorCodes.directoryUnavailable ||
      _isListed && _status?.state is ListingState_Refused;

  /// Whether it may help to ask again after [error].
  static bool _passes(UsirError error) => switch (error.kind) {
    ErrorKind.network || ErrorKind.rateLimited => true,
    // A server without a directory stays without one.
    ErrorKind.unavailable => error.code != UsirErrorCodes.directoryUnavailable,
    _ => false,
  };

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Gaps.m,
      children: [?_notice(context), if (!_isInVain) widget.child],
    );
  }

  /// What there is to say about it, if anything.
  NoticeCard? _notice(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final status = _status;
    if (_error?.code == UsirErrorCodes.directoryUnavailable) {
      return _card(
        Tone.warning,
        texts.adminAnswerNoDirectory,
        texts.adminAnswerNoDirectoryText,
      );
    }
    if (!_isListed) {
      return switch (status?.state) {
        ListingState_Waiting() ||
        ListingState_NoAnswer() ||
        ListingState_Unreachable() => _card(
          Tone.warning,
          texts.adminAnswerStill,
          texts.adminAnswerStillText,
        ),
        _ => null,
      };
    }
    if (status == null) {
      final error = _error;
      return error != null && _passes(error)
          ? _card(Tone.info, null, texts.adminAnswerUnknown)
          : null;
    }
    return switch (status.state) {
      ListingState_Waiting() || ListingState_NotListed() => _card(
        Tone.info,
        texts.adminAnswerWait,
        texts.adminAnswerWaitText,
      ),
      ListingState_Taken() => _card(
        Tone.success,
        texts.adminAnswerTaken,
        texts.adminAnswerTakenText,
      ),
      ListingState_NoAnswer() => _card(
        Tone.warning,
        texts.adminAnswerNone,
        _since(context, status, texts.adminAnswerNoneText),
      ),
      ListingState_Unreachable() => _card(
        Tone.warning,
        texts.adminAnswerUnreachable,
        _since(context, status, texts.adminAnswerUnreachableText),
      ),
      ListingState_Refused(:final reason) => _card(
        Tone.danger,
        texts.adminAnswerRefused,
        _since(context, status, switch (reason) {
          ListingRefusal.communityRemoved => texts.adminAnswerRemoved,
          ListingRefusal.serverRefused => texts.adminAnswerServer,
          ListingRefusal.inviteOnly => texts.adminAnswerInvite,
          ListingRefusal.other => texts.adminAnswerOther,
        }),
        actions: [
          // The official server and its directory have the same operator.
          if (reason == ListingRefusal.communityRemoved &&
              widget.serverName == UsirConstants.officialServerName)
            UsirButton(
              key: const Key('listing.appeal'),
              label: texts.adminAppealHow,
              rank: ButtonRank.plain,
              expand: false,
              onPressed: () => openWebsite(context, WebsitePage.appeals),
            ),
        ],
      ),
    };
  }

  NoticeCard _card(
    Tone tone,
    String? title,
    String text, {
    List<Widget> actions = const [],
  }) => NoticeCard(
    key: const Key('listing.answer'),
    tone: tone,
    title: title,
    text: text,
    actions: actions,
    announce: _change > 0,
  );

  /// [text], and since when it is like that.
  static String _since(
    BuildContext context,
    ListingStatus status,
    String text,
  ) => switch (status.sinceMs) {
    null => text,
    final sinceMs =>
      '$text\n'
          '${CommunityAdminLocalizations.of(context).adminAnswerSince(fullTime(context, DateTime.fromMillisecondsSinceEpoch(sinceMs)))}',
  };
}

/// Whether [a] and [b] say the same in the directory. Two views of a
/// community have lists of their own even where nothing has changed.
bool isSameListing(DirectoryListing? a, DirectoryListing? b) =>
    a?.listed == b?.listed &&
    a?.category == b?.category &&
    a?.lang == b?.lang &&
    listEquals(a?.tags, b?.tags);
