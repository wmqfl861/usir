// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'community_texts.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';

/// The user's nickname in [community], and the way to change it.
class NicknameRow extends StatelessWidget {
  const NicknameRow({
    super.key,
    required this.community,
    required this.readOnly,
  });

  /// The community.
  final CommunityView community;

  /// Whether nothing can be changed now.
  final bool readOnly;

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return SectionRow(
      key: const Key('community.nickname'),
      title: texts.communitiesNickname,
      value: community.nickname ?? texts.communitiesNicknameNone,
      onTap: readOnly
          ? null
          : () => openPage<void>(context, NicknamePage(community: community)),
    );
  }
}

/// Lets the user change what they are called in a community, or go back to
/// the name of the account.
class NicknamePage extends StatefulWidget {
  const NicknamePage({super.key, required this.community});

  /// The community, with the nickname that the user has now.
  final CommunityView community;

  /// The longest nickname that the core library takes, in characters without
  /// the white space around it ([Community.setNickname]).
  static const maxLength = 64;

  @override
  State<NicknamePage> createState() => _NicknamePageState();
}

class _NicknamePageState extends State<NicknamePage> {
  late final _name = TextEditingController(text: widget.community.nickname);
  final _save = UserAction();

  @override
  void dispose() {
    _name.dispose();
    _save.dispose();
    super.dispose();
  }

  String get _wanted => _name.text.trim();

  bool get _maySave =>
      !isTooLong(_wanted, NicknamePage.maxLength) &&
      _wanted != (widget.community.nickname ?? '');

  Future<void> _onSave() async {
    if (!_maySave) return;
    final texts = CommunitiesLocalizations.of(context);
    final core = CoreScope.of(context);
    final name = _wanted;
    final saved = await _save.run(
      () => withCommunity(
        core,
        widget.community.communityId,
        (community) =>
            community.setNickname(nickname: name.isEmpty ? null : name),
      ),
    );
    if (!saved || !mounted) return;
    toast(context, texts.communitiesNicknameSaved);
    closePageOf<void>(context);
  }

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([_name, _save]),
      builder: (context, _) => StepPage(
        heading: texts.communitiesNicknameHeading,
        intro: texts.communitiesNicknameText(
          communityName(context, widget.community.name),
        ),
        actions: [
          UsirButton(
            key: const Key('nickname.save'),
            label: texts.communitiesSave,
            busy: _save.running,
            onPressed: _maySave ? _onSave : null,
          ),
        ],
        children: [
          LabeledField(
            label: texts.communitiesNicknameField,
            field: (label) => TextField(
              key: const Key('nickname.field'),
              controller: _name,
              autofocus: true,
              enabled: !_save.running,
              textInputAction: TextInputAction.done,
              decoration: InputDecoration(
                label: label,
                errorText: tooLongText(
                  context,
                  _name.text,
                  NicknamePage.maxLength,
                ),
              ),
              onChanged: (_) => _save.clear(),
              onSubmitted: (_) => _onSave(),
            ),
          ),
          if (_save.error case final error?)
            ErrorNotice(error: error, text: memberErrorText(context, error)),
          NoticeCard(
            title: texts.communitiesNicknameNote,
            text: texts.communitiesNicknameNoteText,
          ),
        ],
      ),
    );
  }
}
