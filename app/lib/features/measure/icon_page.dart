// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../platform/push.dart';
import '../../shell/user_action.dart';
import 'l10n/measure_localizations.dart';
import 'measure_kit.dart';

/// Asks the tester what the home screen makes of the number of unread
/// messages: every maker does that in its own way, and no app can find out
/// what is on its icon (ADR 0037).
class IconPage extends StatefulWidget {
  const IconPage({super.key, required this.kit, required this.push});

  /// What the pages work with.
  final MeasureKit kit;

  /// What shows the notice, and puts the number on the icon.
  final PhonePush push;

  /// For how many messages the notice stands. A home screen that counts the
  /// notices, and not what they say, comes to another number.
  static const number = 3;

  @override
  State<IconPage> createState() => _IconPageState();
}

class _IconPageState extends State<IconPage> {
  final _working = UserAction();

  /// Whether the notice is there; null before the tester has asked for it.
  bool? _allowed;

  @override
  void dispose() {
    _working.dispose();
    super.dispose();
  }

  Future<void> _show() => _working.run(() async {
    _allowed = await widget.push.tryNumber(IconPage.number);
  });

  Future<void> _choose(IconShows shows) async {
    final kit = widget.kit;
    setState(() => kit.settings = kit.settings.copyWith(icon: shows));
    await _working.run(() => widget.push.tryNumber(0));
  }

  @override
  Widget build(BuildContext context) {
    final texts = MeasureLocalizations.of(context);
    return ListenableBuilder(
      listenable: _working,
      builder: (context, _) => UsirPage(
        title: texts.measureIcon,
        children: [
          NoticeCard(text: texts.measureIconHow(IconPage.number)),
          if (_allowed == false)
            NoticeCard(
              tone: Tone.warning,
              text: texts.measureNoticesNotAllowed,
            ),
          UsirButton(
            key: const Key('measure.icon.show'),
            label: texts.measureIconShow,
            busy: _working.running,
            onPressed: _show,
          ),
          Section(
            title: texts.measureIconSeen,
            children: [
              // Not only once the notice is there: some phones end the app as
              // soon as the tester is on the home screen.
              for (final shows in IconShows.values)
                ChoiceRow(
                  key: Key('measure.icon.${shows.name}'),
                  title: iconText(texts, shows),
                  selected: widget.kit.settings.icon == shows,
                  onTap: _working.running ? null : () => _choose(shows),
                ),
            ],
          ),
        ],
      ),
    );
  }
}

/// What the tester has seen on the icon.
String iconText(MeasureLocalizations texts, IconShows shows) => switch (shows) {
  IconShows.number => texts.measureIconNumber(IconPage.number),
  IconShows.other => texts.measureIconOther,
  IconShows.dot => texts.measureIconDot,
  IconShows.nothing => texts.measureIconNothing,
};
