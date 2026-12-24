// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../communities/community_value.dart';
import 'admin_page.dart';
import 'changes.dart';

/// A page on which the owner of a community decides one thing: what there is
/// to choose or to write, and below it the buttons. Once a change went
/// through it closes with true, unless there is more to see. Until then it
/// says how things stand.
class SettingPage extends StatefulWidget {
  const SettingPage({
    super.key,
    required this.communityId,
    required this.title,
    required this.needs,
    required this.part,
    required this.builder,
    required this.actions,
  });

  /// The community.
  final String communityId;

  /// The title in the bar.
  final String title;

  /// What the user must be allowed to do.
  final CommunityAction needs;

  /// What the changes are about; null for the name and the description, for
  /// which nobody has to wait.
  final CommunityPart? part;

  /// Builds what there is to choose or to write, for the community as it is
  /// now. While it is [locked] nothing can be changed.
  final List<Widget> Function(
    BuildContext context,
    CommunityView community, {
    required bool locked,
  })
  builder;

  /// The buttons, for the community as it is now and what the user wants.
  final List<SettingAction> Function(
    BuildContext context,
    CommunityView community,
  )
  actions;

  @override
  State<SettingPage> createState() => _SettingPageState();
}

/// A button of a [SettingPage].
class SettingAction {
  const SettingAction({
    required this.name,
    required this.label,
    required this.changes,
    this.ask,
    required this.done,
    this.onDone,
    this.rank = ButtonRank.primary,
    this.danger = false,
  });

  /// What tells it from the others: its key is `setting.` and this.
  final String name;

  /// What it does.
  final String label;

  /// What it changes in the community, one after the other. The button is
  /// off while there is nothing to change.
  final List<CommunityChange> changes;

  /// Asks the user whether they are sure, where a change has consequences.
  final Future<bool> Function()? ask;

  /// What to say for a moment once it went through.
  final String done;

  /// What to do then in place of closing the page.
  final VoidCallback? onDone;

  /// How much it stands out.
  final ButtonRank rank;

  /// Whether it cannot be undone.
  final bool danger;
}

class _SettingPageState extends State<SettingPage> {
  final _change = UserAction();

  /// What the user tried last.
  SettingAction? _tried;

  @override
  void dispose() {
    _change.dispose();
    super.dispose();
  }

  Future<void> _on(SettingAction action) async {
    final core = CoreScope.of(context);
    if (action.ask case final ask?) {
      if (!await ask() || !mounted) return;
    }
    _tried = action;
    final changed = await _change.run(() async {
      for (final change in action.changes) {
        await changeCommunity(core, widget.communityId, change);
      }
    });
    if (!changed || !mounted) return;
    toast(context, action.done);
    if (action.onDone case final onDone?) {
      onDone();
    } else {
      closePageOf(context, true);
    }
  }

  /// Whether what came of the last try is still about what the user wants,
  /// and the community is not that way by now.
  bool _stands(List<SettingAction> actions) {
    final tried = _tried;
    final wanted = actions
        .where((action) => action.name == tried?.name)
        .firstOrNull
        ?.changes;
    return tried != null &&
        wanted != null &&
        wanted.isNotEmpty &&
        wanted.every(tried.changes.contains);
  }

  @override
  Widget build(BuildContext context) => ReadOnlyValue(
    builder: (context, readOnly) => PageOfCommunity(
      communityId: widget.communityId,
      membersOnly: true,
      builder: (context, community) => community.actions.contains(widget.needs)
          ? ListenableBuilder(
              listenable: _change,
              builder: (context, _) =>
                  _page(context, community, readOnly: readOnly),
            )
          : AdminPage.custom(
              community: community,
              title: widget.title,
              body: const NotAllowed(),
            ),
    ),
  );

  Widget _page(
    BuildContext context,
    CommunityView community, {
    required bool readOnly,
  }) {
    final actions = widget.actions(context, community);
    final locked = readOnly || _change.running;
    return AdminPage(
      community: community,
      title: widget.title,
      whileClosing: true,
      children: [
        ...widget.builder(context, community, locked: locked),
        Column(
          spacing: Gaps.m,
          children: [
            if (_change.error != null && _stands(actions))
              ChangeOutcome(
                community: community,
                parts: {?widget.part},
                action: _change,
              ),
            for (final action in actions)
              UsirButton(
                key: Key('setting.${action.name}'),
                label: action.label,
                rank: action.rank,
                danger: action.danger,
                busy: _change.running && action.name == _tried?.name,
                onPressed: locked || action.changes.isEmpty
                    ? null
                    : () => _on(action),
              ),
          ],
        ),
      ],
    );
  }
}
