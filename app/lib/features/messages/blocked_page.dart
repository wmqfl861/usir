// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'chat_texts.dart';
import 'l10n/messages_localizations.dart';

/// The accounts that the user blocked, to unblock them. A block outlives the
/// chat, so this is the only place that has them all.
class BlockedPage extends StatefulWidget {
  const BlockedPage({super.key});

  @override
  State<BlockedPage> createState() => _BlockedPageState();
}

class _BlockedPageState extends State<BlockedPage> {
  final _unblock = UserAction();

  /// The entry that is being unblocked.
  String? _current;

  @override
  void dispose() {
    _unblock.dispose();
    super.dispose();
  }

  Future<void> _onUnblock(BlockedAccount account) async {
    _current = account.blockId;
    final unblocked = await _unblock.run(
      () =>
          CoreScope.of(context)
              .chats()
              .unblockAccount(blockId: account.blockId),
    );
    if (unblocked && mounted) {
      toast(context, MessagesLocalizations.of(context).messagesUnblockedToast);
    }
  }

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return UsirPage.custom(
      title: texts.messagesBlockedTitle,
      body: CoreValue(
        stream: (core) => core.chats().blockedAccounts(),
        builder: (context, accounts) {
          if (accounts == null) return const PageLoading();
          if (accounts.isEmpty) {
            return PagePlaceholder(
              icon: Icons.block,
              title: texts.messagesBlockedEmpty,
              text: texts.messagesBlockedNoneText,
            );
          }
          // The core library gives them in no order.
          final sorted = [...accounts]
            ..sort(
              (a, b) =>
                  blockedName(context, a).compareTo(blockedName(context, b)),
            );
          return ContentWidth(
            child: ListenableBuilder(
              listenable: _unblock,
              builder: (context, _) => ListView.separated(
                itemCount: sorted.length + 1,
                itemBuilder: (context, index) => index == 0
                    ? Padding(
                        padding: const EdgeInsets.all(Gaps.l),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          spacing: Gaps.l,
                          children: [
                            Text(
                              texts.messagesBlockedAfter,
                              style: Theme.of(context).textTheme.bodyMedium!
                                  .copyWith(
                                    color: UsirColors.of(context).muted,
                                  ),
                            ),
                            ActionError(
                              action: _unblock,
                              describe: chatErrorText,
                            ),
                          ],
                        ),
                      )
                    : _row(context, sorted[index - 1]),
                separatorBuilder: (context, index) => index == 0
                    ? const SizedBox.shrink()
                    : const ListRowDivider(),
              ),
            ),
          );
        },
      ),
    );
  }

  Widget _row(BuildContext context, BlockedAccount account) {
    final texts = MessagesLocalizations.of(context);
    final name = blockedName(context, account);
    return ListRow(
      key: Key('blocked.${account.blockId}'),
      leading: Avatar(
        id: account.userId ?? account.blockId,
        name: account.name,
        size: ListRow.leadingSize,
      ),
      title: name,
      line: switch (account.userId) {
        null => TextSpan(text: texts.messagesBlockedFromMembers),
        final id when id != name => TextSpan(text: id),
        _ => null,
      },
      wholeLine: account.userId == null,
      trailing: UsirButton(
        key: Key('unblock.${account.blockId}'),
        label: texts.messagesUnblock,
        rank: ButtonRank.plain,
        expand: false,
        busy: _unblock.running && _current == account.blockId,
        onPressed: _unblock.running ? null : () => _onUnblock(account),
      ),
    );
  }
}
