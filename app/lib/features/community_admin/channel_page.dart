// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../communities/community_texts.dart';
import '../communities/l10n/communities_localizations.dart';
import 'l10n/community_admin_localizations.dart';
import 'setting_page.dart';

/// The longest name of a channel that the servers take, in characters.
const maxChannelName = 64;

/// Whether [community] has a channel called [name] besides the one with the
/// key [but]. Two of the same name could not be told apart.
bool _isTaken(CommunityView community, String name, {String? but}) => community
    .channels
    .any((channel) => channel.key != but && channel.name.trim() == name.trim());

/// Lets the owner of a community add a chat channel to it.
class AddChannelPage extends StatefulWidget {
  const AddChannelPage({super.key, required this.communityId});

  /// The community.
  final String communityId;

  @override
  State<AddChannelPage> createState() => _AddChannelPageState();
}

class _AddChannelPageState extends State<AddChannelPage> {
  final _name = TextEditingController();

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    return ListenableBuilder(
      listenable: _name,
      builder: (context, _) => SettingPage(
        communityId: widget.communityId,
        title: texts.adminChannelAdd,
        needs: CommunityAction.manageChannels,
        part: CommunityPart.channels,
        builder: (context, community, {required locked}) => [
          _NameField(
            name: _name,
            isTaken: _isTaken(community, _name.text),
            autofocus: true,
            enabled: !locked,
          ),
          NoticeCard(text: texts.adminChannelAddText),
        ],
        actions: (context, community) {
          final name = _name.text.trim();
          return [
            SettingAction(
              name: 'add',
              label: texts.adminChannelAddNow,
              changes: [
                if (name.isNotEmpty &&
                    !isTooLong(name, maxChannelName) &&
                    !_isTaken(community, name))
                  CommunityChange.addChannel(name: name),
              ],
              done: texts.adminChannelAdded,
            ),
          ];
        },
      ),
    );
  }
}

/// Lets the owner of a community rename one of its channels and, unless it
/// is one of the two that every community has, delete it.
class ChannelPage extends StatefulWidget {
  const ChannelPage({
    super.key,
    required this.communityId,
    required this.channel,
  });

  /// The community.
  final String communityId;

  /// The channel, as it is when the page opens.
  final ChannelView channel;

  @override
  State<ChannelPage> createState() => _ChannelPageState();
}

class _ChannelPageState extends State<ChannelPage> {
  late final _name = TextEditingController(text: widget.channel.name);

  String get _key => widget.channel.key;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  /// The channel as it is now; null when it is gone.
  ChannelView? _in(CommunityView community) =>
      community.channels.where((channel) => channel.key == _key).firstOrNull;

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    return ListenableBuilder(
      listenable: _name,
      builder: (context, _) => SettingPage(
        communityId: widget.communityId,
        title: texts.adminChannel,
        needs: CommunityAction.manageChannels,
        part: CommunityPart.channels,
        builder: (context, community, {required locked}) =>
            switch (_in(community)) {
              null => [NoticeCard(text: texts.adminChannelGone)],
              final channel => [
                _NameField(
                  name: _name,
                  isTaken: _isTaken(community, _name.text, but: _key),
                  enabled: !locked,
                ),
                if (channel.kind != ChannelKind.chat)
                  NoticeCard(text: texts.adminChannelStays(channel.kind.name)),
              ],
            },
        actions: (context, community) => switch (_in(community)) {
          null => const [],
          final channel => [
            _rename(context, community, channel),
            if (channel.kind == ChannelKind.chat) _delete(context, channel),
          ],
        },
      ),
    );
  }

  SettingAction _rename(
    BuildContext context,
    CommunityView community,
    ChannelView channel,
  ) {
    final name = _name.text.trim();
    return SettingAction(
      name: 'save',
      label: CommunitiesLocalizations.of(context).communitiesSave,
      changes: [
        if (name.isNotEmpty &&
            name != channel.name &&
            !isTooLong(name, maxChannelName) &&
            !_isTaken(community, name, but: _key))
          CommunityChange.renameChannel(key: _key, name: name),
      ],
      done: CommunityAdminLocalizations.of(context).adminSaved,
    );
  }

  SettingAction _delete(BuildContext context, ChannelView channel) {
    final texts = CommunityAdminLocalizations.of(context);
    return SettingAction(
      name: 'delete',
      label: texts.adminChannelDelete,
      rank: ButtonRank.secondary,
      danger: true,
      changes: [CommunityChange.removeChannel(key: _key)],
      ask: () => confirm(
        context,
        title: texts.adminChannelDeleteSure(channelName(context, channel.name)),
        text: texts.adminChannelDeleteText,
        confirmLabel: texts.adminChannelDeleteNow,
        danger: true,
      ),
      done: texts.adminChannelDeleted,
    );
  }
}

class _NameField extends StatelessWidget {
  const _NameField({
    required this.name,
    required this.isTaken,
    this.autofocus = false,
    required this.enabled,
  });

  final TextEditingController name;

  /// Whether another channel has this name.
  final bool isTaken;

  final bool autofocus;
  final bool enabled;

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    return LabeledField(
      label: texts.adminChannelField,
      field: (label) => TextField(
        key: const Key('channel.name'),
        controller: name,
        autofocus: autofocus,
        enabled: enabled,
        textInputAction: TextInputAction.done,
        decoration: InputDecoration(
          label: label,
          errorText: isTaken
              ? texts.adminChannelTwice
              : tooLongText(context, name.text, maxChannelName),
        ),
      ),
    );
  }
}
