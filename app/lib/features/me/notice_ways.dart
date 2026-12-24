// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/push.dart';
import '../../design/design.dart';
import '../../generated/usir_constants.g.dart';
import '../../platform/push.dart';
import '../../shell/core_values.dart';
import '../../shell/user_action.dart';
import '../account/l10n/account_localizations.dart';
import '../common/common.dart';
import 'l10n/me_localizations.dart';
import 'setting_rows.dart';

/// Why the user does not hear of new messages while the app is closed, and
/// what helps. What only delays the notices is a matter of
/// [OwnConnectionSteps].
class NoticeProblemCard extends StatefulWidget {
  const NoticeProblemCard({
    super.key,
    required this.push,
    required this.problem,
  });

  /// What the phone does so that notices come.
  final PhonePush push;

  /// What is wrong; not [NoticeProblem.heldBack].
  final NoticeProblem problem;

  @override
  State<NoticeProblemCard> createState() => _NoticeProblemCardState();
}

class _NoticeProblemCardState extends State<NoticeProblemCard> {
  final _stayConnected = UserAction();

  @override
  void dispose() {
    _stayConnected.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    final NoticeWays(:possible, :chosen) = widget.push.ways.value;
    // The phone may have it no more, whatever the user chose.
    final isGone = chosen != null && !possible.contains(chosen);
    return switch (widget.problem) {
      NoticeProblem.notAllowed => NoticeCard(
        tone: Tone.warning,
        title: texts.meNoticeNotAllowed,
        text: texts.meNoticeNotAllowedText,
        actions: [
          UsirButton(
            key: const Key('notifications.settings'),
            label: CommonLocalizations.of(context).commonOpenSettings,
            rank: ButtonRank.secondary,
            expand: false,
            onPressed: widget.push.openSettings,
          ),
        ],
      ),
      NoticeProblem.noService => _noService(
        texts,
        texts.meNoticeNoService(
          // An iPhone has nothing to choose from.
          possible.isEmpty ? 'apple' : '${chosen?.name}${isGone ? 'Gone' : ''}',
        ),
      ),
      NoticeProblem.serviceNotSupported => _noService(
        texts,
        texts.meNoticeNotSupported(_distributorServices(context)),
      ),
      NoticeProblem.heldBack => const SizedBox.shrink(),
    };
  }

  Widget _noService(MeLocalizations texts, String text) => ListenableBuilder(
    listenable: _stayConnected,
    builder: (context, _) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Gaps.m,
      children: [
        NoticeCard(
          tone: Tone.warning,
          title: texts.meNoticeNone,
          text: text,
          actions: [
            if (widget.push.ways.value.possible.contains(
              NoticeWay.ownConnection,
            ))
              UsirButton(
                key: const Key('notifications.useOwn'),
                label: texts.meNoticeUseOwn,
                rank: ButtonRank.secondary,
                expand: false,
                busy: _stayConnected.running,
                onPressed: () => _stayConnected.run(
                  () => widget.push.choose(NoticeWay.ownConnection),
                ),
              ),
          ],
        ),
        if (_stayConnected.error case final error?) ErrorNotice(error: error),
      ],
    ),
  );

  /// The push services that a distributor can use, but for Google's: a phone
  /// that can use that one needs no distributor.
  static String _distributorServices(BuildContext context) => UsirConstants
      .pushServices
      .where((host) => host != 'fcm.googleapis.com')
      .join(AccountLocalizations.of(context).accountListComma);
}

/// The ways for notices to come to this phone while the app is closed, for
/// the user to choose from, and which one is in use.
class NoticeWaysSection extends StatelessWidget {
  const NoticeWaysSection({super.key, required this.push});

  /// What the phone does so that notices come.
  final PhonePush push;

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    final NoticeWays(:possible, :chosen) = push.ways.value;
    final hasGoogle = possible.contains(NoticeWay.google);
    final hasDistributor = possible.contains(NoticeWay.unifiedPush);
    return CoreValue(
      stream: (core) => core.push().state(),
      builder: (context, state) => SettingChoices<NoticeWay?>(
        title: texts.meNoticeWays,
        footer: _now(texts, state),
        choices: [
          SettingChoice(
            key: const Key('notifications.auto'),
            value: null,
            title: texts.meNoticeAuto,
            subtitle: texts.meNoticeAutoText,
          ),
          SettingChoice(
            key: const Key('notifications.google'),
            value: NoticeWay.google,
            title: texts.meNoticeGoogle,
            subtitle: hasGoogle ? null : texts.meNoticeGoogleMissing,
            isPossible: hasGoogle,
          ),
          SettingChoice(
            key: const Key('notifications.unifiedPush'),
            value: NoticeWay.unifiedPush,
            title: texts.meNoticeUnifiedPush,
            subtitle: hasDistributor
                ? texts.meNoticeUnifiedPushText
                : texts.meNoticeUnifiedPushMissing,
            isPossible: hasDistributor,
          ),
          SettingChoice(
            key: const Key('notifications.own'),
            value: NoticeWay.ownConnection,
            title: texts.meNoticeOwn,
            subtitle: texts.meNoticeOwnText,
            isPossible: possible.contains(NoticeWay.ownConnection),
          ),
        ],
        value: chosen,
        onChange: push.choose,
      ),
    );
  }

  /// What is in use; null while that is nothing, or not known.
  String? _now(MeLocalizations texts, PushState? state) {
    if (push.problem.value case final problem?
        when problem != NoticeProblem.heldBack) {
      return null;
    }
    if (push.ways.value.chosen == NoticeWay.ownConnection) {
      return texts.meNoticeNowOwn;
    }
    return switch (state) {
      PushState(way: _?, registered: false) => texts.meNoticeRegistering,
      PushState(way: PushWay_Google()) => texts.meNoticeNowGoogle,
      PushState(way: PushWay_UnifiedPush(:final service)) =>
        texts.meNoticeNowUnifiedPush(service),
      _ => null,
    };
  }
}

/// What the user has to do so that the phone lets the app stay connected
/// ([NoticeWay.ownConnection]).
class OwnConnectionSteps extends StatelessWidget {
  const OwnConnectionSteps({super.key, required this.push});

  /// What the phone does so that notices come.
  final PhonePush push;

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    final isHeldBack = push.problem.value == NoticeProblem.heldBack;
    return Section(
      title: texts.meNoticeSteps,
      children: [
        SectionRow(
          key: const Key('notifications.battery'),
          title: texts.meNoticeBattery,
          subtitle: isHeldBack
              ? texts.meNoticeBatteryText
              : texts.meNoticeBatteryDone,
          trailing: isHeldBack
              ? null
              : Icon(Icons.check, color: UsirColors.of(context).accent),
          onTap: isHeldBack ? push.askToWorkAsleep : null,
        ),
        MakersSettingsRow(push: push),
      ],
    );
  }
}

/// What helps with the other ways as well, on a phone whose maker ends apps
/// that are not on the screen ([NoticeWays.maker]).
class LateNoticesSection extends StatelessWidget {
  const LateNoticesSection({super.key, required this.push});

  /// What the phone does so that notices come.
  final PhonePush push;

  @override
  Widget build(BuildContext context) => Section(
    title: MeLocalizations.of(context).meNoticeLate,
    children: [MakersSettingsRow(push: push)],
  );
}

/// Leads to the settings that the makers of phones have added, where the user
/// lets the app start by itself and work in the background. No phone tells
/// how they are set.
class MakersSettingsRow extends StatelessWidget {
  const MakersSettingsRow({super.key, required this.push});

  /// What the phone does so that notices come.
  final PhonePush push;

  @override
  Widget build(BuildContext context) {
    final texts = MeLocalizations.of(context);
    // What the switches are called there.
    final names = switch (push.ways.value.maker) {
      PhoneMaker.huawei => 'launch',
      PhoneMaker.xiaomi || PhoneMaker.oppo || PhoneMaker.vivo => 'start',
      PhoneMaker.samsung => 'sleep',
      null => 'unknown',
    };
    return SectionRow(
      key: const Key('notifications.background'),
      title: texts.meNoticeBackground(names),
      subtitle: texts.meNoticeBackgroundText(names),
      onTap: push.openMakersSettings,
    );
  }
}
