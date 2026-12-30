// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'key_quiz_page.dart';
import 'key_setup.dart';
import 'key_texts.dart';
import 'l10n/keys_localizations.dart';

/// The 12 words of a new key, for the user to write down. From here they go
/// to [KeyQuizPage], and back here when they got a word wrong.
class KeyWordsPage extends StatefulWidget {
  const KeyWordsPage({super.key, required this.setup});

  /// The key.
  final KeySetup setup;

  @override
  State<KeyWordsPage> createState() => _KeyWordsPageState();
}

class _KeyWordsPageState extends State<KeyWordsPage> {
  final _load = UserAction();
  List<String>? _words;

  /// Whether the user has just got a word wrong.
  bool _wrong = false;

  @override
  void initState() {
    super.initState();
    _show();
  }

  @override
  void dispose() {
    _load.dispose();
    super.dispose();
  }

  Future<void> _show() => _load.run(() async {
    final words = await widget.setup.key.words();
    if (mounted) setState(() => _words = words);
  });

  bool get _isEnglish => _words!.first.codeUnitAt(0) < 0x80;

  Future<void> _changeLanguage() async {
    final texts = KeysLocalizations.of(context);
    final language = _isEnglish
        ? MnemonicLanguage.chineseSimplified
        : MnemonicLanguage.english;
    final sure = await confirm(
      context,
      title: texts.keysWordsChangeTitle,
      text: texts.keysWordsChangeText,
      confirmLabel: texts.keysWordsChange,
    );
    if (sure && mounted) await _makeAnother(language);
  }

  Future<void> _makeAnother(MnemonicLanguage language) async {
    setState(() {
      // They are void from now on, also when this fails.
      _words = null;
      _wrong = false;
      _retry = () => _makeAnother(language);
    });
    await _load.run(() async {
      await widget.setup.makeAnother(language);
      final words = await widget.setup.key.words();
      if (mounted) setState(() => _words = words);
    });
  }

  late VoidCallback _retry = _show;

  Future<void> _check() async {
    final right = await openPage<bool>(
      context,
      KeyQuizPage(setup: widget.setup),
    );
    if (right == false && mounted) setState(() => _wrong = true);
  }

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    return SecretScreen(
      child: ListenableBuilder(
        listenable: _load,
        builder: (context, _) {
          final words = _words;
          return StepPage(
            heading: texts.keysWordsHeading,
            intro: texts.keysWordsIntro,
            actions: [
              if (words != null) ...[
                UsirButton(
                  key: const Key('keys.written'),
                  label: texts.keysWordsDone,
                  onPressed: _check,
                ),
                UsirButton(
                  key: const Key('keys.language'),
                  label: _isEnglish
                      ? texts.keysWordsToChinese
                      : texts.keysWordsToEnglish,
                  rank: ButtonRank.plain,
                  onPressed: _changeLanguage,
                ),
              ],
            ],
            children: [
              if (_wrong)
                NoticeCard(
                  tone: Tone.danger,
                  text: texts.keysWordsWrong,
                  announce: true,
                ),
              if (words != null)
                _Words(words: words)
              else if (_load.error case final error?)
                ErrorNotice(
                  error: error,
                  text: keyErrorText(
                    context,
                    error,
                    server: widget.setup.key.serverName(),
                    registers: true,
                  ),
                  actions: [
                    UsirButton(
                      key: const Key('keys.retry'),
                      label: CommonLocalizations.of(context).commonRetry,
                      rank: ButtonRank.plain,
                      expand: false,
                      onPressed: _retry,
                    ),
                  ],
                )
              else
                const SizedBox(height: 200, child: PageLoading()),
            ],
          );
        },
      ),
    );
  }
}

/// The words with their places, in two columns where they fit.
class _Words extends StatelessWidget {
  const _Words({required this.words});

  final List<String> words;

  /// How wide a column of them is.
  double _widthOfColumn(BuildContext context) {
    final painter = TextPainter(
      text: TextSpan(text: words.join('\n'), style: _Word.styleOf(context)),
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
    )..layout();
    final widest = painter.width;
    painter.dispose();
    return Gaps.l + _Word.widthOfPlace(context) + Gaps.m + widest + Gaps.l;
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final fits = 2 * _widthOfColumn(context) <= constraints.maxWidth;
      final columns = fits ? 2 : 1;
      final rows = (words.length / columns).ceil();
      return Section(
        children: [
          Padding(
            padding: const EdgeInsets.symmetric(vertical: Gaps.s),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                for (var column = 0; column < columns; column++)
                  Expanded(
                    // Read out one column after the other.
                    child: Semantics(
                      container: true,
                      explicitChildNodes: true,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          for (
                            var i = column * rows;
                            i < words.length && i < (column + 1) * rows;
                            i++
                          )
                            _Word(place: i + 1, word: words[i]),
                        ],
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ],
      );
    },
  );
}

class _Word extends StatelessWidget {
  const _Word({required this.place, required this.word});

  final int place;
  final String word;

  static double widthOfPlace(BuildContext context) =>
      MediaQuery.textScalerOf(context).scale(20);

  static TextStyle styleOf(BuildContext context) =>
      Theme.of(context).textTheme.titleMedium!;

  @override
  Widget build(BuildContext context) {
    final texts = Theme.of(context).textTheme;
    return MergeSemantics(
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: Gaps.l,
          vertical: Gaps.s,
        ),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.baseline,
          textBaseline: TextBaseline.alphabetic,
          spacing: Gaps.m,
          children: [
            ConstrainedBox(
              constraints: BoxConstraints(minWidth: widthOfPlace(context)),
              child: Text(
                '$place',
                textAlign: TextAlign.end,
                style: texts.bodyMedium!.copyWith(
                  color: UsirColors.of(context).muted,
                ),
              ),
            ),
            Flexible(
              child: WholeText(
                word,
                key: Key('keys.place.$place'),
                style: styleOf(context),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
