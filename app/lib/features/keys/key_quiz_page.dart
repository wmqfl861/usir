// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'key_setup.dart';
import 'key_texts.dart';
import 'l10n/keys_localizations.dart';

/// Asks for some of the 12 words, to see that the user has them. Closes with
/// false when one of them is wrong, for the user to look at the words
/// again; goes on to what comes after the backup when they are right.
class KeyQuizPage extends StatefulWidget {
  const KeyQuizPage({super.key, required this.setup});

  /// The key.
  final KeySetup setup;

  @override
  State<KeyQuizPage> createState() => _KeyQuizPageState();
}

class _KeyQuizPageState extends State<KeyQuizPage> {
  final _action = UserAction();
  List<int> _places = const [];
  List<TextEditingController> _words = const [];

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    _action.dispose();
    for (final word in _words) {
      word.dispose();
    }
    super.dispose();
  }

  Future<void> _load() => _action.run(() async {
    final places = await widget.setup.key.quiz();
    if (!mounted) return;
    setState(() {
      _places = places;
      _words = [for (final _ in places) TextEditingController()];
    });
  });

  bool get _isFilledIn => _words.every((word) => word.text.trim().isNotEmpty);

  Future<void> _check() async {
    late bool right;
    final answered = await _action.run(
      () async => right = await widget.setup.key.answerQuiz(
        words: [for (final word in _words) word.text.trim()],
      ),
    );
    if (!answered || !mounted) return;
    if (right) {
      widget.setup.onBackedUp(context);
    } else {
      closePageOf(context, false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    return SecretScreen(
      child: ListenableBuilder(
        listenable: Listenable.merge([_action, ..._words]),
        builder: (context, _) => StepPage(
          heading: texts.keysQuizHeading,
          intro: texts.keysQuizIntro,
          actions: [
            UsirButton(
              key: const Key('keys.check'),
              label: texts.keysQuizCheck,
              busy: _places.isNotEmpty && _action.running,
              onPressed: _places.isNotEmpty && _isFilledIn ? _check : null,
            ),
          ],
          children: [
            if (_places.isNotEmpty)
              Column(
                spacing: Gaps.l,
                children: [
                  for (final (index, place) in _places.indexed)
                    LabeledField(
                      label: texts.keysQuizWord(place),
                      field: (label) => TextField(
                        key: Key('keys.word.$index'),
                        controller: _words[index],
                        enabled: !_action.running,
                        autofocus: index == 0,
                        autocorrect: false,
                        enableSuggestions: false,
                        enableIMEPersonalizedLearning: false,
                        textInputAction: index + 1 < _places.length
                            ? TextInputAction.next
                            : TextInputAction.done,
                        decoration: InputDecoration(label: label),
                        onSubmitted: index + 1 < _places.length
                            ? null
                            : (_) {
                                if (_isFilledIn) _check();
                              },
                      ),
                    ),
                ],
              ),
            if (_action.error case final error?)
              ErrorNotice(
                error: error,
                text: keyErrorText(
                  context,
                  error,
                  server: widget.setup.key.serverName(),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
