// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/directory.dart';
import '../../design/design.dart';
import '../../shell/languages.dart';
import '../communities/community_texts.dart';
import '../communities/l10n/communities_localizations.dart';
import '../directory/categories.dart';
import 'l10n/community_admin_localizations.dart';
import 'listing_answer.dart';
import 'setting_page.dart';

/// Lets the owner of a community put it into the public directory, change
/// what it says there, and take it out again, and tells them what the
/// directory makes of it.
class ListingPage extends StatefulWidget {
  const ListingPage({super.key, required this.community});

  /// The community, as it is when the page opens.
  final CommunityView community;

  /// As many tags as the servers take.
  static const maxTags = 5;

  /// The longest tag that the servers take, in characters.
  static const maxTagLength = 32;

  /// The languages to choose from, as tags of BCP 47. The directory finds
  /// those of the first part as well: `zh` finds `zh-Hans`.
  static const languages = [
    'zh-Hans',
    'zh-Hant',
    'en',
    'ja',
    'ko',
    'es',
    'fr',
    'de',
    'pt',
    'ru',
    'ar',
    'vi',
    'th',
    'id',
  ];

  @override
  State<ListingPage> createState() => _ListingPageState();
}

class _ListingPageState extends State<ListingPage> {
  late final DirectoryListing? _before = widget.community.settings?.listing;
  late String? _category = _before?.category;
  late final List<String> _tags = [...?_before?.tags];

  /// The language that the user chose, or that the community has; null for
  /// that of the app.
  late String? _language = _before?.lang;

  /// Another tag, while the user writes it.
  final _tag = TextEditingController();

  @override
  void dispose() {
    _tag.dispose();
    super.dispose();
  }

  /// What is in the field; the app writes the sign before a tag by itself.
  String get _typed => _tag.text.trim().replaceFirst(RegExp('^[#＃]+'), '');

  bool get _isTwice =>
      _tags.any((tag) => tag.toLowerCase() == _typed.toLowerCase());

  bool get _fits => !_isTwice && !isTooLong(_typed, ListingPage.maxTagLength);

  void _onTag() {
    if (_typed.isEmpty || !_fits) return;
    setState(() => _tags.add(_typed));
    _tag.clear();
  }

  /// The community says what the user wanted. What the directory makes of it
  /// comes in a moment, at the top of the page.
  void _onListed() {
    _onTag();
    FocusScope.of(context).unfocus();
    final scroll = PrimaryScrollController.of(context);
    if (MediaQuery.disableAnimationsOf(context)) {
      scroll.jumpTo(0);
    } else {
      scroll.animateTo(
        0,
        duration: const Duration(milliseconds: 300),
        curve: Curves.easeOut,
      );
    }
  }

  String _languageName(BuildContext context, String tag) =>
      CommunityAdminLocalizations.of(context).adminLanguage(
        ListingPage.languages.contains(tag) ? tag.replaceAll('-', '') : tag,
      );

  Future<void> _onLanguage(BuildContext context, String now) async {
    final chosen = await choose<String>(
      context,
      title: CommunityAdminLocalizations.of(context).adminListingLang,
      choices: [
        for (final tag in {...ListingPage.languages, now})
          Choice(value: tag, label: _languageName(context, tag)),
      ],
    );
    if (chosen != null && mounted) setState(() => _language = chosen);
  }

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    final language = _language ?? languageTag(Localizations.localeOf(context));
    return CategoriesValue(
      // None at all is no better than not knowing them.
      builder: (context, categories) => ListenableBuilder(
        listenable: _tag,
        builder: (context, _) => SettingPage(
          communityId: widget.community.communityId,
          title: texts.adminListing,
          needs: CommunityAction.editListing,
          part: CommunityPart.listing,
          builder: (context, community, {required locked}) => [
            ListingAnswer(
              communityId: community.communityId,
              serverName: community.serverName,
              listing: community.settings?.listing,
              child: NoticeCard(text: texts.adminListingText),
            ),
            _categories(context, categories ?? const [], locked: locked),
            _tagsSection(context, locked: locked),
            Section(
              // What the directory says stands above once it is listed.
              footer: community.settings?.listing?.listed ?? false
                  ? null
                  : texts.adminListingSlow,
              children: [
                SectionRow(
                  key: const Key('listing.language'),
                  title: texts.adminListingLang,
                  value: _languageName(context, language),
                  onTap: locked ? null : () => _onLanguage(context, language),
                ),
              ],
            ),
          ],
          actions: (context, community) =>
              _actions(context, community, categories ?? const [], language),
        ),
      ),
    );
  }

  Widget _categories(
    BuildContext context,
    List<DirectoryCategory> categories, {
    required bool locked,
  }) {
    final texts = CommunityAdminLocalizations.of(context);
    return Section(
      title: texts.adminListingCategory,
      children: [
        Padding(
          padding: const EdgeInsets.all(Gaps.l),
          child: categories.isEmpty
              ? Text(texts.adminListingCategoryNone)
              : Wrap(
                  spacing: Gaps.s,
                  children: [
                    for (final category in categories)
                      DirectoryChip(
                        key: Key('listing.category.${category.key}'),
                        label: categoryName(context, category),
                        selected: category.key == _category,
                        onTap: locked
                            ? null
                            : () => setState(() => _category = category.key),
                      ),
                  ],
                ),
        ),
      ],
    );
  }

  Widget _tagsSection(BuildContext context, {required bool locked}) {
    final texts = CommunityAdminLocalizations.of(context);
    return Section(
      title: texts.adminListingTags,
      children: [
        Padding(
          padding: const EdgeInsets.all(Gaps.l),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Gaps.s,
            children: [
              if (_tags.isNotEmpty)
                Wrap(
                  spacing: Gaps.s,
                  children: [
                    for (final tag in _tags)
                      TagChip(
                        key: Key('listing.tag.$tag'),
                        label: '#$tag',
                        offLabel: texts.adminListingTagOff,
                        onOff: locked
                            ? null
                            : () => setState(() => _tags.remove(tag)),
                      ),
                  ],
                ),
              if (_tags.length < ListingPage.maxTags)
                HintedField(
                  hint: texts.adminListingTagField,
                  controller: _tag,
                  field: (hint) => TextField(
                    key: const Key('listing.field'),
                    controller: _tag,
                    enabled: !locked,
                    textInputAction: TextInputAction.done,
                    // The keyboard stays for the next one.
                    onEditingComplete: _onTag,
                    decoration: InputDecoration(
                      hintText: hint,
                      errorText: _isTwice
                          ? texts.adminListingTagTwice
                          : tooLongText(
                              context,
                              _typed,
                              ListingPage.maxTagLength,
                            ),
                      suffixIcon: _typed.isEmpty
                          ? null
                          : IconButton(
                              key: const Key('listing.addTag'),
                              tooltip: texts.adminListingTagAdd,
                              icon: const Icon(Icons.add),
                              onPressed: locked || !_fits ? null : _onTag,
                            ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ],
    );
  }

  /// What the community is to say in the directory; null while something is
  /// missing or does not fit. What is still in the field counts as a tag.
  CommunityChange_List? _wanted(
    List<DirectoryCategory> categories,
    String language,
  ) {
    final category = _category;
    // The directory may have given up the one that the community has.
    final isKnown =
        categories.isEmpty || categories.any((c) => c.key == category);
    final tags = [..._tags, if (_typed.isNotEmpty) _typed];
    return category == null ||
            !isKnown ||
            tags.isEmpty ||
            tags.length > ListingPage.maxTags ||
            !_fits
        ? null
        : CommunityChange_List(category: category, tags: tags, lang: language);
  }

  List<SettingAction> _actions(
    BuildContext context,
    CommunityView community,
    List<DirectoryCategory> categories,
    String language,
  ) {
    final texts = CommunityAdminLocalizations.of(context);
    final wanted = _wanted(categories, language);
    final now = community.settings?.listing;
    final listed = now?.listed ?? false;
    final isSo =
        wanted != null &&
        isSameListing(
          now,
          DirectoryListing(
            listed: true,
            category: wanted.category,
            tags: wanted.tags,
            lang: wanted.lang,
          ),
        );
    return [
      SettingAction(
        name: 'list',
        label: listed
            ? CommunitiesLocalizations.of(context).communitiesSave
            : texts.adminList,
        changes: [if (wanted != null && !isSo) wanted],
        done: listed ? texts.adminSaved : texts.adminListed,
        onDone: _onListed,
      ),
      if (listed)
        SettingAction(
          name: 'unlist',
          label: texts.adminUnlist,
          rank: ButtonRank.secondary,
          danger: true,
          changes: const [CommunityChange.unlist()],
          ask: () => confirm(
            context,
            title: texts.adminUnlistSure,
            text: texts.adminUnlistText,
            confirmLabel: texts.adminUnlist,
            danger: true,
          ),
          done: texts.adminUnlisted,
        ),
    ];
  }
}
