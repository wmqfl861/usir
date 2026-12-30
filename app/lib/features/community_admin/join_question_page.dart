// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../communities/community_texts.dart';
import '../communities/l10n/communities_localizations.dart';
import 'l10n/community_admin_localizations.dart';
import 'setting_page.dart';

/// Lets the owner of a community choose what applicants are asked, if
/// anything.
class JoinQuestionPage extends StatefulWidget {
  const JoinQuestionPage({super.key, required this.community});

  /// The community, as it is when the page opens.
  final CommunityView community;

  /// The longest question that the servers take, in characters.
  static const maxLength = 500;

  @override
  State<JoinQuestionPage> createState() => _JoinQuestionPageState();
}

class _JoinQuestionPageState extends State<JoinQuestionPage> {
  late final _question = TextEditingController(
    text: widget.community.settings?.joinQuestion,
  );

  @override
  void dispose() {
    _question.dispose();
    super.dispose();
  }

  List<CommunityChange> _changes(CommunityView community) {
    final question = _question.text.trim();
    return [
      if (!isTooLong(question, JoinQuestionPage.maxLength) &&
          question != (community.settings?.joinQuestion?.trim() ?? ''))
        CommunityChange.joinQuestion(
          question: question.isEmpty ? null : question,
        ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    return ListenableBuilder(
      listenable: _question,
      builder: (context, _) => SettingPage(
        communityId: widget.community.communityId,
        title: texts.adminQuestion,
        needs: CommunityAction.editJoinQuestion,
        part: CommunityPart.joinQuestion,
        builder: (context, community, {required locked}) => [
          LabeledField(
            label: texts.adminQuestionField,
            field: (label) => TextField(
              key: const Key('question.field'),
              controller: _question,
              enabled: !locked,
              minLines: 3,
              maxLines: 8,
              textCapitalization: TextCapitalization.sentences,
              decoration: InputDecoration(
                label: label,
                alignLabelWithHint: true,
                errorText: tooLongText(
                  context,
                  _question.text,
                  JoinQuestionPage.maxLength,
                ),
              ),
            ),
          ),
          NoticeCard(text: texts.adminQuestionText),
        ],
        actions: (context, community) => [
          SettingAction(
            name: 'save',
            label: CommunitiesLocalizations.of(context).communitiesSave,
            changes: _changes(community),
            done: texts.adminSaved,
          ),
        ],
      ),
    );
  }
}
