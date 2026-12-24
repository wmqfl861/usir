// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/widgets.dart';

import '../core_api/generated/api/error.dart';
import '../core_api/generated/api/push.dart';
import '../features/communities/community_page.dart';
import '../features/messages/private_chat_page.dart';
import '../platform/push.dart';
import 'core_scope.dart';
import 'navigation.dart';

/// Hands the pages below what the phone does so that the user hears of new
/// messages while the app is closed ([pushOf]), and keeps the notice that
/// they tapped until the account is there and the tabs open its conversation
/// ([tappedOf], [FollowTappedNotices]).
class PhoneNotices extends StatefulWidget {
  const PhoneNotices({super.key, required this.push, required this.child});

  /// What the phone does; null on one where the app cannot do that yet.
  final PhonePush? push;

  /// The app.
  final Widget child;

  /// What the phone does so that notices come; null on one where the app
  /// cannot do that yet.
  static PhonePush? pushOf(BuildContext context) => _of(context).push;

  /// The room of the notice that the user tapped last, until somebody goes
  /// there: who does sets this to null.
  static ValueNotifier<String?> tappedOf(BuildContext context) =>
      _of(context).tapped;

  static _NoticesScope _of(BuildContext context) {
    final scope = context.dependOnInheritedWidgetOfExactType<_NoticesScope>();
    assert(scope != null, 'no PhoneNotices above this widget');
    return scope!;
  }

  @override
  State<PhoneNotices> createState() => _PhoneNoticesState();
}

class _PhoneNoticesState extends State<PhoneNotices> {
  final _tapped = ValueNotifier<String?>(null);
  StreamSubscription<String>? _taps;

  @override
  void initState() {
    super.initState();
    _listen();
  }

  @override
  void didUpdateWidget(PhoneNotices oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(widget.push, oldWidget.push)) _listen();
  }

  @override
  void dispose() {
    _taps?.cancel();
    _tapped.dispose();
    super.dispose();
  }

  void _listen() {
    _taps?.cancel();
    _taps = widget.push?.tapped.listen((room) => _tapped.value = room);
  }

  @override
  Widget build(BuildContext context) =>
      _NoticesScope(push: widget.push, tapped: _tapped, child: widget.child);
}

class _NoticesScope extends InheritedWidget {
  const _NoticesScope({
    required this.push,
    required this.tapped,
    required super.child,
  });

  final PhonePush? push;
  final ValueNotifier<String?> tapped;

  @override
  bool updateShouldNotify(_NoticesScope oldWidget) =>
      !identical(push, oldWidget.push);
}

/// Opens the conversation of the notice that the user tapped, for as long as
/// [child] is there: the tabs, which need an account just as the
/// conversations do.
class FollowTappedNotices extends StatefulWidget {
  const FollowTappedNotices({super.key, required this.child});

  /// The first page with an account.
  final Widget child;

  @override
  State<FollowTappedNotices> createState() => _FollowTappedNoticesState();
}

class _FollowTappedNoticesState extends State<FollowTappedNotices> {
  ValueNotifier<String?>? _tapped;

  /// How many notices the user has tapped: the last one counts.
  int _taps = 0;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final tapped = PhoneNotices.tappedOf(context);
    if (identical(tapped, _tapped)) return;
    _tapped?.removeListener(_follow);
    _tapped = tapped..addListener(_follow);
    // The tap may have started the app.
    WidgetsBinding.instance.addPostFrameCallback((_) => _follow());
  }

  @override
  void dispose() {
    _tapped?.removeListener(_follow);
    super.dispose();
  }

  Future<void> _follow() async {
    final room = _tapped?.value;
    if (room == null || !mounted) return;
    _tapped!.value = null;
    final tap = ++_taps;
    final NoticePlace? place;
    try {
      place = await CoreScope.of(context).push().placeOf(roomId: room);
    } on UsirError {
      // The app is open, which is all that there is to do.
      return;
    }
    if (place == null || !mounted || tap != _taps) return;
    _open(place);
  }

  /// On top of what is there: the user goes back to it, and what they were
  /// doing goes on.
  void _open(NoticePlace place) {
    final onTop = pageOnTop(context);
    switch (place) {
      case NoticePlace_Chat(:final chatId):
        // They left the app with the chat open.
        if (onTop case PrivateChatPage(chatId: final open)
            when open == chatId) {
          return;
        }
        openPage<void>(context, PrivateChatPage(chatId: chatId));
      case NoticePlace_Channel(:final communityId, :final channelId):
        final page = CommunityPage(
          communityId: communityId,
          channel: channelId,
        );
        final isOpen = switch (onTop) {
          CommunityPage(communityId: final open) => open == communityId,
          _ => false,
        };
        // It may show another channel.
        isOpen
            ? replacePage<void>(context, page)
            : openPage<void>(context, page);
    }
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
