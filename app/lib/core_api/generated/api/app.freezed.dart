// SPDX-License-Identifier: AGPL-3.0-only

// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'app.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$LinkTarget {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkTarget);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'LinkTarget()';
}


}

/// @nodoc
class $LinkTargetCopyWith<$Res>  {
$LinkTargetCopyWith(LinkTarget _, $Res Function(LinkTarget) __);
}


/// Adds pattern-matching-related methods to [LinkTarget].
extension LinkTargetPatterns on LinkTarget {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( LinkTarget_User value)?  user,TResult Function( LinkTarget_Community value)?  community,required TResult orElse(),}){
final _that = this;
switch (_that) {
case LinkTarget_User() when user != null:
return user(_that);case LinkTarget_Community() when community != null:
return community(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( LinkTarget_User value)  user,required TResult Function( LinkTarget_Community value)  community,}){
final _that = this;
switch (_that) {
case LinkTarget_User():
return user(_that);case LinkTarget_Community():
return community(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( LinkTarget_User value)?  user,TResult? Function( LinkTarget_Community value)?  community,}){
final _that = this;
switch (_that) {
case LinkTarget_User() when user != null:
return user(_that);case LinkTarget_Community() when community != null:
return community(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String userId)?  user,TResult Function( String communityId)?  community,required TResult orElse(),}) {final _that = this;
switch (_that) {
case LinkTarget_User() when user != null:
return user(_that.userId);case LinkTarget_Community() when community != null:
return community(_that.communityId);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String userId)  user,required TResult Function( String communityId)  community,}) {final _that = this;
switch (_that) {
case LinkTarget_User():
return user(_that.userId);case LinkTarget_Community():
return community(_that.communityId);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String userId)?  user,TResult? Function( String communityId)?  community,}) {final _that = this;
switch (_that) {
case LinkTarget_User() when user != null:
return user(_that.userId);case LinkTarget_Community() when community != null:
return community(_that.communityId);case _:
  return null;

}
}

}

/// @nodoc


class LinkTarget_User extends LinkTarget {
  const LinkTarget_User({required this.userId}): super._();
  

/// The account; opaque.
 final  String userId;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkTarget_UserCopyWith<LinkTarget_User> get copyWith => _$LinkTarget_UserCopyWithImpl<LinkTarget_User>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkTarget_User&&(identical(other.userId, userId) || other.userId == userId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,userId);
}

@override
String toString() {
    return 'LinkTarget.user(userId: $userId)';
}


}

/// @nodoc
abstract mixin class $LinkTarget_UserCopyWith<$Res> implements $LinkTargetCopyWith<$Res> {
  factory $LinkTarget_UserCopyWith(LinkTarget_User value, $Res Function(LinkTarget_User) _then) = _$LinkTarget_UserCopyWithImpl;
@useResult
$Res call({
 String userId
});




}
/// @nodoc
class _$LinkTarget_UserCopyWithImpl<$Res>
    implements $LinkTarget_UserCopyWith<$Res> {
  _$LinkTarget_UserCopyWithImpl(this._self, this._then);

  final LinkTarget_User _self;
  final $Res Function(LinkTarget_User) _then;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? userId = null,}) {
  return _then(LinkTarget_User(
userId: null == userId ? _self.userId : userId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class LinkTarget_Community extends LinkTarget {
  const LinkTarget_Community({required this.communityId}): super._();
  

/// The community; opaque.
 final  String communityId;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkTarget_CommunityCopyWith<LinkTarget_Community> get copyWith => _$LinkTarget_CommunityCopyWithImpl<LinkTarget_Community>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkTarget_Community&&(identical(other.communityId, communityId) || other.communityId == communityId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,communityId);
}

@override
String toString() {
    return 'LinkTarget.community(communityId: $communityId)';
}


}

/// @nodoc
abstract mixin class $LinkTarget_CommunityCopyWith<$Res> implements $LinkTargetCopyWith<$Res> {
  factory $LinkTarget_CommunityCopyWith(LinkTarget_Community value, $Res Function(LinkTarget_Community) _then) = _$LinkTarget_CommunityCopyWithImpl;
@useResult
$Res call({
 String communityId
});




}
/// @nodoc
class _$LinkTarget_CommunityCopyWithImpl<$Res>
    implements $LinkTarget_CommunityCopyWith<$Res> {
  _$LinkTarget_CommunityCopyWithImpl(this._self, this._then);

  final LinkTarget_Community _self;
  final $Res Function(LinkTarget_Community) _then;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? communityId = null,}) {
  return _then(LinkTarget_Community(
communityId: null == communityId ? _self.communityId : communityId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

// dart format on
