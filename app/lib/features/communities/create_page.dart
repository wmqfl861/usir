// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/communities.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../messages/nameless_note.dart';
import 'community_page.dart';
import 'community_texts.dart';
import 'community_value.dart';
import 'l10n/communities_localizations.dart';
import 'retention.dart';

/// What the user has said so far of the community to create. The pages share
/// it, so that going back and forth loses nothing.
class _Draft {
  String name = '';
  String description = '';
  JoinMode? joinMode;
  int? retentionDays;
}

const _steps = 3;

/// Creates a community on the server of the account, in three steps: what it
/// is called, how people join it, and how long its chat messages are kept.
/// Everything but the encryption can be changed later.
class CreateCommunityPage extends StatefulWidget {
  const CreateCommunityPage({super.key});

  /// The longest name that the servers take, in characters.
  static const maxName = 64;

  /// The longest description that the servers take, in characters.
  static const maxDescription = 1000;

  @override
  State<CreateCommunityPage> createState() => _CreateCommunityPageState();
}

class _CreateCommunityPageState extends State<CreateCommunityPage> {
  final _draft = _Draft();
  final _name = TextEditingController();
  final _description = TextEditingController();

  @override
  void dispose() {
    _name.dispose();
    _description.dispose();
    super.dispose();
  }

  void _onNext() {
    _draft
      ..name = _name.text.trim()
      ..description = _description.text.trim();
    openPage<void>(context, _JoinModePage(draft: _draft));
  }

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.settings().server(),
    builder: (context, server) => CommunitiesValue(
      builder: (context, communities) => ListenableBuilder(
        listenable: Listenable.merge([_name, _description]),
        builder: (context, _) =>
            _page(context, _full(context, server?.limits, communities)),
      ),
    ),
  );

  /// Which limit of the server is in the way, if the phone knows of one. The
  /// server has the last word: it may allow a new account less.
  String? _full(
    BuildContext context,
    ServerLimits? limits,
    List<CommunityView>? communities,
  ) {
    final texts = CommunitiesLocalizations.of(context);
    final joined = [
      for (final community in communities ?? const <CommunityView>[])
        if (community.state is CommunityState_Member) community,
    ];
    final owned = joined.where((c) => c.role == CommunityRole.owner);
    return switch (limits) {
      ServerLimits(ownedCommunities: final max?) when owned.length >= max =>
        texts.communitiesLimitOwnedMax(max),
      ServerLimits(joinedCommunities: final max?) when joined.length >= max =>
        texts.communitiesLimitJoinedMax(max),
      _ => null,
    };
  }

  Widget _page(BuildContext context, String? full) {
    final texts = CommunitiesLocalizations.of(context);
    if (full != null) {
      return StepPage(
        heading: texts.communitiesCreate,
        children: [
          NoticeCard(
            key: const Key('create.full'),
            tone: Tone.warning,
            text: full,
          ),
        ],
      );
    }
    final name = tooLongText(context, _name.text, CreateCommunityPage.maxName);
    final description = tooLongText(
      context,
      _description.text,
      CreateCommunityPage.maxDescription,
    );
    return StepPage(
      step: (1, _steps),
      heading: texts.communitiesNewName,
      intro: texts.communitiesNewNameText,
      actions: [
        UsirButton(
          key: const Key('create.next'),
          label: CommonLocalizations.of(context).commonNext,
          onPressed:
              _name.text.trim().isEmpty || name != null || description != null
              ? null
              : _onNext,
        ),
      ],
      children: [
        LabeledField(
          label: texts.communitiesName,
          field: (label) => TextField(
            key: const Key('create.name'),
            controller: _name,
            autofocus: true,
            textInputAction: TextInputAction.next,
            decoration: InputDecoration(label: label, errorText: name),
          ),
        ),
        LabeledField(
          label: texts.communitiesDescriptionField,
          field: (label) => TextField(
            key: const Key('create.description'),
            controller: _description,
            minLines: 3,
            maxLines: 8,
            textCapitalization: TextCapitalization.sentences,
            decoration: InputDecoration(
              label: label,
              alignLabelWithHint: true,
              errorText: description,
            ),
          ),
        ),
      ],
    );
  }
}

/// The step that asks how people join: also the choice whether the community
/// is encrypted.
class _JoinModePage extends StatefulWidget {
  const _JoinModePage({required this.draft});

  final _Draft draft;

  @override
  State<_JoinModePage> createState() => _JoinModePageState();
}

class _JoinModePageState extends State<_JoinModePage> {
  _Draft get _draft => widget.draft;

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return StepPage(
      step: (2, _steps),
      heading: texts.communitiesNewJoinMode,
      actions: [
        UsirButton(
          key: const Key('create.next'),
          label: CommonLocalizations.of(context).commonNext,
          // Nothing is chosen beforehand: it cannot all be taken back later.
          onPressed: _draft.joinMode == null
              ? null
              : () => openPage<void>(context, _RetentionPage(draft: _draft)),
        ),
      ],
      children: [
        Section(
          footer: texts.communitiesNewJoinModeNote,
          children: [
            for (final mode in JoinMode.values)
              ChoiceRow(
                key: Key('create.mode.${mode.name}'),
                leading: Icon(mode.icon),
                title: mode.label(context),
                subtitle: switch (mode) {
                  JoinMode.open => texts.communitiesNewOpenText,
                  JoinMode.approval => texts.communitiesNewApprovalText,
                  JoinMode.invite => texts.communitiesNewInviteText,
                },
                selected: mode == _draft.joinMode,
                onTap: () => setState(() => _draft.joinMode = mode),
              ),
          ],
        ),
      ],
    );
  }
}

/// The last step: how long the chat messages are kept, what the community
/// will be, and creating it.
class _RetentionPage extends StatefulWidget {
  const _RetentionPage({required this.draft});

  final _Draft draft;

  @override
  State<_RetentionPage> createState() => _RetentionPageState();
}

class _RetentionPageState extends State<_RetentionPage> {
  final _create = UserAction();

  _Draft get _draft => widget.draft;

  @override
  void dispose() {
    _create.dispose();
    super.dispose();
  }

  Future<void> _onCreate(int? days) async {
    final texts = CommunitiesLocalizations.of(context);
    final communities = CoreScope.of(context).communities();
    final description = _draft.description;
    String? id;
    final created = await _create.run(
      () async => id = await communities.createCommunity(
        community: NewCommunity(
          name: _draft.name,
          description: description.isEmpty ? null : description,
          joinMode: _draft.joinMode!,
          retentionDays: days,
        ),
      ),
    );
    if (!created || !mounted) return;
    toast(context, texts.communitiesCreated);
    replacePageOf(context, CommunityPage(communityId: id!), overFirst: true);
  }

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.settings().server(),
    builder: (context, server) => ReadOnlyValue(
      builder: (context, readOnly) => ListenableBuilder(
        listenable: _create,
        builder: (context, _) => _page(context, server, readOnly: readOnly),
      ),
    ),
  );

  Widget _page(
    BuildContext context,
    ServerInfo? server, {
    required bool readOnly,
  }) {
    final texts = CommunitiesLocalizations.of(context);
    final mode = _draft.joinMode!;
    // Without an answer from the server it takes its own default.
    final choices = server == null
        ? const <int>[]
        : retentionChoices(server.retention);
    final days = choices.contains(_draft.retentionDays)
        ? _draft.retentionDays
        : server?.retention.communityDaysDefault ?? choices.lastOrNull;
    return StepPage(
      step: (3, _steps),
      heading: texts.communitiesNewRetention,
      intro: texts.communitiesRetentionText,
      actions: [
        NamelessNote(
          text: texts.communitiesOwnNameless(memberName(context, null)),
          readOnly: readOnly || _create.running,
          child: UsirButton(
            key: const Key('create.now'),
            label: texts.communitiesCreate,
            busy: _create.running,
            onPressed: readOnly ? null : () => _onCreate(days),
          ),
        ),
      ],
      children: [
        if (choices.isEmpty)
          NoticeCard(text: texts.communitiesNewRetentionDefault)
        else
          RetentionChoice(
            choices: choices,
            days: days,
            onChange: _create.running
                ? null
                : (days) => setState(() => _draft.retentionDays = days),
          ),
        Section(
          children: [
            SectionRow(
              title: _draft.name,
              subtitle: '${mode.label(context)} · ${mode.mark(context)}',
            ),
            if (server != null)
              SectionRow(
                title: texts.communitiesServer,
                value: server.serverName,
              ),
          ],
        ),
        if (readOnly)
          NoticeCard(tone: Tone.warning, text: texts.communitiesReadOnly),
        if (_create.error case final error?)
          ErrorNotice(error: error, text: _errorText(context, error)),
      ],
    );
  }

  /// Why it did not work. When the server gave no proper answer, the community
  /// may exist all the same: trying again goes on with that one, as long as
  /// nothing about it is different.
  String _errorText(BuildContext context, UsirError error) {
    final text = communityErrorText(context, error);
    return switch (error.kind) {
      ErrorKind.network || ErrorKind.unavailable || ErrorKind.rateLimited =>
        '$text\n${CommunitiesLocalizations.of(context).communitiesCreateUnsure}',
      _ => text,
    };
  }
}
