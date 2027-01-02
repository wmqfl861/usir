// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../generated/usir_constants.g.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/website.dart';
import '../account/operator_contact.dart';
import '../common/common.dart';
import '../communities/community_value.dart';
import '../reports/why_operator.dart';
import 'l10n/community_admin_localizations.dart';

/// What the directory makes of a community, for its owner, above [child].
///
/// A community is listed as soon as its server says so, but the directory
/// decides for itself, and later. The server gets to know, and nobody tells
/// the app: this asks when it appears and after each change, and goes on for
/// as long as something is still to come. What the server got to know long
/// ago, it asks the directory again now that the owner wants to know: that
/// comes a few seconds later.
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

  /// The server asks the directory again about an answer that is older.
  static const fresh = Duration(minutes: 10);

  /// How often this asks for what comes of that. The directory may be out of
  /// reach, and then the old answer is all there is.
  static const renewals = 3;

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

  /// How often this has asked again because the answer was old.
  int _renewals = 0;

  /// Whether it says something else than at first.
  bool _isNews = false;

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
      final before = _status;
      _isNews |=
          status != null && before != null && status.state != before.state;
      // What it said before stays until it says something else.
      _status = status ?? before;
      _error = error;
    });
    final isDecided = switch (status?.state) {
      ListingState_Taken() || ListingState_Refused() =>
        !_isOld(status!) || _renewals++ >= ListingAnswer.renewals,
      // The server is about to notice that it is listed now.
      ListingState_NotListed() => !_isListed,
      ListingState_Waiting() ||
      ListingState_NoAnswer() ||
      ListingState_Unreachable() => false,
      null => !_passes(error!),
    };
    if (!isDecided) _askLater();
  }

  /// Whether the server is asking the directory again now, because what it
  /// said is not [ListingAnswer.fresh].
  static bool _isOld(ListingStatus status) => switch (status.answeredAtMs) {
    null => false,
    final answeredAtMs =>
      clock.now().difference(
            DateTime.fromMillisecondsSinceEpoch(answeredAtMs),
          ) >
          ListingAnswer.fresh,
  };

  /// Whether the community does not get into the directory, however it is
  /// listed.
  bool get _isInVain =>
      _error?.code == UsirErrorCodes.directoryUnavailable ||
      _isListed && _status?.state is ListingState_Refused;

  /// Whether [_notice] sends the user to the operator of the server. How to
  /// reach the one of the official server is on the website.
  bool get _isUpToOperator {
    if (widget.serverName == UsirConstants.officialServerName) return false;
    if (_error?.code == UsirErrorCodes.directoryUnavailable) return true;
    return _isListed &&
        switch (_status) {
          ListingStatus(state: ListingState_Unreachable()) => true,
          ListingStatus(
            state: ListingState_Refused(:final reason),
            :final directory,
          ) =>
            switch (reason) {
              ListingRefusal.communityRemoved => !_isOfficialDirectory(
                directory,
              ),
              ListingRefusal.inviteOnly => false,
              ListingRefusal.serverRefused || ListingRefusal.other => true,
            },
          _ => false,
        };
  }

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
    return CoreValue(
      stream: (core) => core.settings().server(),
      builder: (context, own) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Gaps.m,
        children: [
          ?_notice(context),
          ?_whyRemoved(),
          if (own?.serverName == widget.serverName && _isUpToOperator)
            OperatorContactSection(
              server: own!,
              saysNeeds: _status?.removal?.message == null,
            ),
          if (!_isInVain) widget.child,
        ],
      ),
    );
  }

  /// What the operator of the directory told the server about why they
  /// removed the community, if they have.
  Widget? _whyRemoved() => switch (_status) {
    ListingStatus(
      removal: ListingRemoval(
        :final removedAtMs,
        :final reason,
        :final message,
      ),
    )
        when _isListed =>
      OperatorTold(key: const Key('listing.why'), (
        atMs: removedAtMs,
        reason: reason,
        message: message,
      )),
    _ => null,
  };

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
          ListingRefusal.communityRemoved => switch (status.directory) {
            _officialDirectory => texts.adminAnswerRemoved,
            null => texts.adminAnswerRemovedAsk,
            final directory => texts.adminAnswerRemovedBy(directory),
          },
          ListingRefusal.serverRefused => texts.adminAnswerServer,
          ListingRefusal.inviteOnly => texts.adminAnswerInvite,
          ListingRefusal.other => texts.adminAnswerOther,
        }),
        actions: [
          if (reason == ListingRefusal.communityRemoved &&
              _isOfficialDirectory(status.directory))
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
    announce: _change > 0 || _isNews,
  );

  /// The directory of the official server, which other servers use as well.
  static const _officialDirectory =
      'directory.${UsirConstants.officialServerName}';

  /// Whether the appeals page of the website is for what this directory
  /// does. A server that is too old to name it has the official one if it is
  /// the official server.
  bool _isOfficialDirectory(String? directory) => directory == null
      ? widget.serverName == UsirConstants.officialServerName
      : directory == _officialDirectory;

  /// [text], and since when it is like that.
  static String _since(
    BuildContext context,
    ListingStatus status,
    String text,
  ) => switch (status.removal?.removedAtMs ?? status.sinceMs) {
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
