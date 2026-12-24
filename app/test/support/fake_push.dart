// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:usir_app/platform/push.dart';

/// What a phone does so that the user hears of new messages while the app is
/// closed. By default it runs Android, has Google's push service, and all is
/// well; an iPhone has no [ways].
class FakePush implements PhonePush {
  FakePush({
    List<NoticeWay> possible = const [
      NoticeWay.google,
      NoticeWay.ownConnection,
    ],
    NoticeWay? chosen,
    PhoneMaker? maker,
    NoticeProblem? problem,
  }) : ways = ValueNotifier(
         NoticeWays(possible: possible, chosen: chosen, maker: maker),
       ),
       problem = ValueNotifier(problem);

  @override
  final ValueNotifier<NoticeWays> ways;

  @override
  final ValueNotifier<NoticeProblem?> problem;

  final _tapped = StreamController<String>();

  /// Whether the phone lets the app work while it sleeps.
  bool worksAsleep = false;

  /// How the user answers when the phone asks them about that.
  bool allowsToWorkAsleep = true;

  /// How often the user was led to the settings about notifications.
  int settingsOpened = 0;

  /// And to those of the phone's maker.
  int makersSettingsOpened = 0;

  @override
  Stream<String> get tapped => _tapped.stream;

  /// The user taps the notice about [room].
  void tapNotice(String room) => _tapped.add(room);

  @override
  Future<void> choose(NoticeWay? way) async {
    final NoticeWays(:possible, :maker) = ways.value;
    ways.value = NoticeWays(possible: possible, chosen: way, maker: maker);
    _look();
  }

  @override
  Future<void> askToWorkAsleep() async {
    worksAsleep = allowsToWorkAsleep;
    _look();
  }

  @override
  Future<void> openSettings() async => settingsOpened++;

  @override
  Future<void> openMakersSettings() async => makersSettingsOpened++;

  void _look() => problem.value =
      ways.value.chosen == NoticeWay.ownConnection && !worksAsleep
      ? NoticeProblem.heldBack
      : null;

  @override
  void dispose() {
    _tapped.close();
    ways.dispose();
    problem.dispose();
  }
}
