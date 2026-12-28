// SPDX-License-Identifier: AGPL-3.0-only

// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'security.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$ContactIdentityState {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ContactIdentityState);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ContactIdentityState()';
}


}

/// @nodoc
class $ContactIdentityStateCopyWith<$Res>  {
$ContactIdentityStateCopyWith(ContactIdentityState _, $Res Function(ContactIdentityState) __);
}


/// Adds pattern-matching-related methods to [ContactIdentityState].
extension ContactIdentityStatePatterns on ContactIdentityState {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ContactIdentityState_Fine value)?  fine,TResult Function( ContactIdentityState_NotSetUp value)?  notSetUp,TResult Function( ContactIdentityState_Changed value)?  changed,TResult Function( ContactIdentityState_Unconfirmed value)?  unconfirmed,TResult Function( ContactIdentityState_Updating value)?  updating,TResult Function( ContactIdentityState_Unproven value)?  unproven,TResult Function( ContactIdentityState_Warning value)?  warning,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ContactIdentityState_Fine() when fine != null:
return fine(_that);case ContactIdentityState_NotSetUp() when notSetUp != null:
return notSetUp(_that);case ContactIdentityState_Changed() when changed != null:
return changed(_that);case ContactIdentityState_Unconfirmed() when unconfirmed != null:
return unconfirmed(_that);case ContactIdentityState_Updating() when updating != null:
return updating(_that);case ContactIdentityState_Unproven() when unproven != null:
return unproven(_that);case ContactIdentityState_Warning() when warning != null:
return warning(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ContactIdentityState_Fine value)  fine,required TResult Function( ContactIdentityState_NotSetUp value)  notSetUp,required TResult Function( ContactIdentityState_Changed value)  changed,required TResult Function( ContactIdentityState_Unconfirmed value)  unconfirmed,required TResult Function( ContactIdentityState_Updating value)  updating,required TResult Function( ContactIdentityState_Unproven value)  unproven,required TResult Function( ContactIdentityState_Warning value)  warning,}){
final _that = this;
switch (_that) {
case ContactIdentityState_Fine():
return fine(_that);case ContactIdentityState_NotSetUp():
return notSetUp(_that);case ContactIdentityState_Changed():
return changed(_that);case ContactIdentityState_Unconfirmed():
return unconfirmed(_that);case ContactIdentityState_Updating():
return updating(_that);case ContactIdentityState_Unproven():
return unproven(_that);case ContactIdentityState_Warning():
return warning(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ContactIdentityState_Fine value)?  fine,TResult? Function( ContactIdentityState_NotSetUp value)?  notSetUp,TResult? Function( ContactIdentityState_Changed value)?  changed,TResult? Function( ContactIdentityState_Unconfirmed value)?  unconfirmed,TResult? Function( ContactIdentityState_Updating value)?  updating,TResult? Function( ContactIdentityState_Unproven value)?  unproven,TResult? Function( ContactIdentityState_Warning value)?  warning,}){
final _that = this;
switch (_that) {
case ContactIdentityState_Fine() when fine != null:
return fine(_that);case ContactIdentityState_NotSetUp() when notSetUp != null:
return notSetUp(_that);case ContactIdentityState_Changed() when changed != null:
return changed(_that);case ContactIdentityState_Unconfirmed() when unconfirmed != null:
return unconfirmed(_that);case ContactIdentityState_Updating() when updating != null:
return updating(_that);case ContactIdentityState_Unproven() when unproven != null:
return unproven(_that);case ContactIdentityState_Warning() when warning != null:
return warning(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  fine,TResult Function()?  notSetUp,TResult Function( IdentityChange change,  bool wasVerifiedInPerson)?  changed,TResult Function()?  unconfirmed,TResult Function()?  updating,TResult Function()?  unproven,TResult Function( WarningReason reason)?  warning,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ContactIdentityState_Fine() when fine != null:
return fine();case ContactIdentityState_NotSetUp() when notSetUp != null:
return notSetUp();case ContactIdentityState_Changed() when changed != null:
return changed(_that.change,_that.wasVerifiedInPerson);case ContactIdentityState_Unconfirmed() when unconfirmed != null:
return unconfirmed();case ContactIdentityState_Updating() when updating != null:
return updating();case ContactIdentityState_Unproven() when unproven != null:
return unproven();case ContactIdentityState_Warning() when warning != null:
return warning(_that.reason);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  fine,required TResult Function()  notSetUp,required TResult Function( IdentityChange change,  bool wasVerifiedInPerson)  changed,required TResult Function()  unconfirmed,required TResult Function()  updating,required TResult Function()  unproven,required TResult Function( WarningReason reason)  warning,}) {final _that = this;
switch (_that) {
case ContactIdentityState_Fine():
return fine();case ContactIdentityState_NotSetUp():
return notSetUp();case ContactIdentityState_Changed():
return changed(_that.change,_that.wasVerifiedInPerson);case ContactIdentityState_Unconfirmed():
return unconfirmed();case ContactIdentityState_Updating():
return updating();case ContactIdentityState_Unproven():
return unproven();case ContactIdentityState_Warning():
return warning(_that.reason);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  fine,TResult? Function()?  notSetUp,TResult? Function( IdentityChange change,  bool wasVerifiedInPerson)?  changed,TResult? Function()?  unconfirmed,TResult? Function()?  updating,TResult? Function()?  unproven,TResult? Function( WarningReason reason)?  warning,}) {final _that = this;
switch (_that) {
case ContactIdentityState_Fine() when fine != null:
return fine();case ContactIdentityState_NotSetUp() when notSetUp != null:
return notSetUp();case ContactIdentityState_Changed() when changed != null:
return changed(_that.change,_that.wasVerifiedInPerson);case ContactIdentityState_Unconfirmed() when unconfirmed != null:
return unconfirmed();case ContactIdentityState_Updating() when updating != null:
return updating();case ContactIdentityState_Unproven() when unproven != null:
return unproven();case ContactIdentityState_Warning() when warning != null:
return warning(_that.reason);case _:
  return null;

}
}

}

/// @nodoc


class ContactIdentityState_Fine extends ContactIdentityState {
  const ContactIdentityState_Fine(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ContactIdentityState_Fine);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ContactIdentityState.fine()';
}


}




/// @nodoc


class ContactIdentityState_NotSetUp extends ContactIdentityState {
  const ContactIdentityState_NotSetUp(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ContactIdentityState_NotSetUp);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ContactIdentityState.notSetUp()';
}


}




/// @nodoc


class ContactIdentityState_Changed extends ContactIdentityState {
  const ContactIdentityState_Changed({required this.change, required this.wasVerifiedInPerson}): super._();
  

/// What changed.
 final  IdentityChange change;
/// The user had verified the identity from before in person. The
/// app then suggests to meet again and scan the new code rather
/// than only to confirm.
 final  bool wasVerifiedInPerson;

/// Create a copy of ContactIdentityState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ContactIdentityState_ChangedCopyWith<ContactIdentityState_Changed> get copyWith => _$ContactIdentityState_ChangedCopyWithImpl<ContactIdentityState_Changed>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ContactIdentityState_Changed&&(identical(other.change, change) || other.change == change)&&(identical(other.wasVerifiedInPerson, wasVerifiedInPerson) || other.wasVerifiedInPerson == wasVerifiedInPerson));
}


@override
int get hashCode {
    return Object.hash(runtimeType,change,wasVerifiedInPerson);
}

@override
String toString() {
    return 'ContactIdentityState.changed(change: $change, wasVerifiedInPerson: $wasVerifiedInPerson)';
}


}

/// @nodoc
abstract mixin class $ContactIdentityState_ChangedCopyWith<$Res> implements $ContactIdentityStateCopyWith<$Res> {
  factory $ContactIdentityState_ChangedCopyWith(ContactIdentityState_Changed value, $Res Function(ContactIdentityState_Changed) _then) = _$ContactIdentityState_ChangedCopyWithImpl;
@useResult
$Res call({
 IdentityChange change, bool wasVerifiedInPerson
});


$IdentityChangeCopyWith<$Res> get change;

}
/// @nodoc
class _$ContactIdentityState_ChangedCopyWithImpl<$Res>
    implements $ContactIdentityState_ChangedCopyWith<$Res> {
  _$ContactIdentityState_ChangedCopyWithImpl(this._self, this._then);

  final ContactIdentityState_Changed _self;
  final $Res Function(ContactIdentityState_Changed) _then;

/// Create a copy of ContactIdentityState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? change = null,Object? wasVerifiedInPerson = null,}) {
  return _then(ContactIdentityState_Changed(
change: null == change ? _self.change : change // ignore: cast_nullable_to_non_nullable
as IdentityChange,wasVerifiedInPerson: null == wasVerifiedInPerson ? _self.wasVerifiedInPerson : wasVerifiedInPerson // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}

/// Create a copy of ContactIdentityState
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$IdentityChangeCopyWith<$Res> get change {
  
  return $IdentityChangeCopyWith<$Res>(_self.change, (value) {
    return _then(_self.copyWith(change: value));
  });
}
}

/// @nodoc


class ContactIdentityState_Unconfirmed extends ContactIdentityState {
  const ContactIdentityState_Unconfirmed(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ContactIdentityState_Unconfirmed);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ContactIdentityState.unconfirmed()';
}


}




/// @nodoc


class ContactIdentityState_Updating extends ContactIdentityState {
  const ContactIdentityState_Updating(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ContactIdentityState_Updating);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ContactIdentityState.updating()';
}


}




/// @nodoc


class ContactIdentityState_Unproven extends ContactIdentityState {
  const ContactIdentityState_Unproven(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ContactIdentityState_Unproven);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ContactIdentityState.unproven()';
}


}




/// @nodoc


class ContactIdentityState_Warning extends ContactIdentityState {
  const ContactIdentityState_Warning({required this.reason}): super._();
  

/// Why, where the app has something of its own to say about it.
 final  WarningReason reason;

/// Create a copy of ContactIdentityState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ContactIdentityState_WarningCopyWith<ContactIdentityState_Warning> get copyWith => _$ContactIdentityState_WarningCopyWithImpl<ContactIdentityState_Warning>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ContactIdentityState_Warning&&(identical(other.reason, reason) || other.reason == reason));
}


@override
int get hashCode {
    return Object.hash(runtimeType,reason);
}

@override
String toString() {
    return 'ContactIdentityState.warning(reason: $reason)';
}


}

/// @nodoc
abstract mixin class $ContactIdentityState_WarningCopyWith<$Res> implements $ContactIdentityStateCopyWith<$Res> {
  factory $ContactIdentityState_WarningCopyWith(ContactIdentityState_Warning value, $Res Function(ContactIdentityState_Warning) _then) = _$ContactIdentityState_WarningCopyWithImpl;
@useResult
$Res call({
 WarningReason reason
});




}
/// @nodoc
class _$ContactIdentityState_WarningCopyWithImpl<$Res>
    implements $ContactIdentityState_WarningCopyWith<$Res> {
  _$ContactIdentityState_WarningCopyWithImpl(this._self, this._then);

  final ContactIdentityState_Warning _self;
  final $Res Function(ContactIdentityState_Warning) _then;

/// Create a copy of ContactIdentityState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? reason = null,}) {
  return _then(ContactIdentityState_Warning(
reason: null == reason ? _self.reason : reason // ignore: cast_nullable_to_non_nullable
as WarningReason,
  ));
}


}

/// @nodoc
mixin _$ContactRef {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ContactRef);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ContactRef()';
}


}

/// @nodoc
class $ContactRefCopyWith<$Res>  {
$ContactRefCopyWith(ContactRef _, $Res Function(ContactRef) __);
}


/// Adds pattern-matching-related methods to [ContactRef].
extension ContactRefPatterns on ContactRef {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ContactRef_User value)?  user,TResult Function( ContactRef_Member value)?  member,TResult Function( ContactRef_Chat value)?  chat,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ContactRef_User() when user != null:
return user(_that);case ContactRef_Member() when member != null:
return member(_that);case ContactRef_Chat() when chat != null:
return chat(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ContactRef_User value)  user,required TResult Function( ContactRef_Member value)  member,required TResult Function( ContactRef_Chat value)  chat,}){
final _that = this;
switch (_that) {
case ContactRef_User():
return user(_that);case ContactRef_Member():
return member(_that);case ContactRef_Chat():
return chat(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ContactRef_User value)?  user,TResult? Function( ContactRef_Member value)?  member,TResult? Function( ContactRef_Chat value)?  chat,}){
final _that = this;
switch (_that) {
case ContactRef_User() when user != null:
return user(_that);case ContactRef_Member() when member != null:
return member(_that);case ContactRef_Chat() when chat != null:
return chat(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String userId)?  user,TResult Function( String communityId,  String memberId)?  member,TResult Function( String chatId)?  chat,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ContactRef_User() when user != null:
return user(_that.userId);case ContactRef_Member() when member != null:
return member(_that.communityId,_that.memberId);case ContactRef_Chat() when chat != null:
return chat(_that.chatId);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String userId)  user,required TResult Function( String communityId,  String memberId)  member,required TResult Function( String chatId)  chat,}) {final _that = this;
switch (_that) {
case ContactRef_User():
return user(_that.userId);case ContactRef_Member():
return member(_that.communityId,_that.memberId);case ContactRef_Chat():
return chat(_that.chatId);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String userId)?  user,TResult? Function( String communityId,  String memberId)?  member,TResult? Function( String chatId)?  chat,}) {final _that = this;
switch (_that) {
case ContactRef_User() when user != null:
return user(_that.userId);case ContactRef_Member() when member != null:
return member(_that.communityId,_that.memberId);case ContactRef_Chat() when chat != null:
return chat(_that.chatId);case _:
  return null;

}
}

}

/// @nodoc


class ContactRef_User extends ContactRef {
  const ContactRef_User({required this.userId}): super._();
  

/// The account.
 final  String userId;

/// Create a copy of ContactRef
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ContactRef_UserCopyWith<ContactRef_User> get copyWith => _$ContactRef_UserCopyWithImpl<ContactRef_User>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ContactRef_User&&(identical(other.userId, userId) || other.userId == userId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,userId);
}

@override
String toString() {
    return 'ContactRef.user(userId: $userId)';
}


}

/// @nodoc
abstract mixin class $ContactRef_UserCopyWith<$Res> implements $ContactRefCopyWith<$Res> {
  factory $ContactRef_UserCopyWith(ContactRef_User value, $Res Function(ContactRef_User) _then) = _$ContactRef_UserCopyWithImpl;
@useResult
$Res call({
 String userId
});




}
/// @nodoc
class _$ContactRef_UserCopyWithImpl<$Res>
    implements $ContactRef_UserCopyWith<$Res> {
  _$ContactRef_UserCopyWithImpl(this._self, this._then);

  final ContactRef_User _self;
  final $Res Function(ContactRef_User) _then;

/// Create a copy of ContactRef
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? userId = null,}) {
  return _then(ContactRef_User(
userId: null == userId ? _self.userId : userId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class ContactRef_Member extends ContactRef {
  const ContactRef_Member({required this.communityId, required this.memberId}): super._();
  

/// The community.
 final  String communityId;
/// The `handle` of the entry.
 final  String memberId;

/// Create a copy of ContactRef
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ContactRef_MemberCopyWith<ContactRef_Member> get copyWith => _$ContactRef_MemberCopyWithImpl<ContactRef_Member>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ContactRef_Member&&(identical(other.communityId, communityId) || other.communityId == communityId)&&(identical(other.memberId, memberId) || other.memberId == memberId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,communityId,memberId);
}

@override
String toString() {
    return 'ContactRef.member(communityId: $communityId, memberId: $memberId)';
}


}

/// @nodoc
abstract mixin class $ContactRef_MemberCopyWith<$Res> implements $ContactRefCopyWith<$Res> {
  factory $ContactRef_MemberCopyWith(ContactRef_Member value, $Res Function(ContactRef_Member) _then) = _$ContactRef_MemberCopyWithImpl;
@useResult
$Res call({
 String communityId, String memberId
});




}
/// @nodoc
class _$ContactRef_MemberCopyWithImpl<$Res>
    implements $ContactRef_MemberCopyWith<$Res> {
  _$ContactRef_MemberCopyWithImpl(this._self, this._then);

  final ContactRef_Member _self;
  final $Res Function(ContactRef_Member) _then;

/// Create a copy of ContactRef
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? communityId = null,Object? memberId = null,}) {
  return _then(ContactRef_Member(
communityId: null == communityId ? _self.communityId : communityId // ignore: cast_nullable_to_non_nullable
as String,memberId: null == memberId ? _self.memberId : memberId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class ContactRef_Chat extends ContactRef {
  const ContactRef_Chat({required this.chatId}): super._();
  

/// The chat.
 final  String chatId;

/// Create a copy of ContactRef
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ContactRef_ChatCopyWith<ContactRef_Chat> get copyWith => _$ContactRef_ChatCopyWithImpl<ContactRef_Chat>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ContactRef_Chat&&(identical(other.chatId, chatId) || other.chatId == chatId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,chatId);
}

@override
String toString() {
    return 'ContactRef.chat(chatId: $chatId)';
}


}

/// @nodoc
abstract mixin class $ContactRef_ChatCopyWith<$Res> implements $ContactRefCopyWith<$Res> {
  factory $ContactRef_ChatCopyWith(ContactRef_Chat value, $Res Function(ContactRef_Chat) _then) = _$ContactRef_ChatCopyWithImpl;
@useResult
$Res call({
 String chatId
});




}
/// @nodoc
class _$ContactRef_ChatCopyWithImpl<$Res>
    implements $ContactRef_ChatCopyWith<$Res> {
  _$ContactRef_ChatCopyWithImpl(this._self, this._then);

  final ContactRef_Chat _self;
  final $Res Function(ContactRef_Chat) _then;

/// Create a copy of ContactRef
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? chatId = null,}) {
  return _then(ContactRef_Chat(
chatId: null == chatId ? _self.chatId : chatId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$IdentityChange {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is IdentityChange);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'IdentityChange()';
}


}

/// @nodoc
class $IdentityChangeCopyWith<$Res>  {
$IdentityChangeCopyWith(IdentityChange _, $Res Function(IdentityChange) __);
}


/// Adds pattern-matching-related methods to [IdentityChange].
extension IdentityChangePatterns on IdentityChange {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( IdentityChange_Reset value)?  reset,TResult Function( IdentityChange_KeyReplaced value)?  keyReplaced,TResult Function( IdentityChange_OtherAccount value)?  otherAccount,TResult Function( IdentityChange_NotAsScanned value)?  notAsScanned,required TResult orElse(),}){
final _that = this;
switch (_that) {
case IdentityChange_Reset() when reset != null:
return reset(_that);case IdentityChange_KeyReplaced() when keyReplaced != null:
return keyReplaced(_that);case IdentityChange_OtherAccount() when otherAccount != null:
return otherAccount(_that);case IdentityChange_NotAsScanned() when notAsScanned != null:
return notAsScanned(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( IdentityChange_Reset value)  reset,required TResult Function( IdentityChange_KeyReplaced value)  keyReplaced,required TResult Function( IdentityChange_OtherAccount value)  otherAccount,required TResult Function( IdentityChange_NotAsScanned value)  notAsScanned,}){
final _that = this;
switch (_that) {
case IdentityChange_Reset():
return reset(_that);case IdentityChange_KeyReplaced():
return keyReplaced(_that);case IdentityChange_OtherAccount():
return otherAccount(_that);case IdentityChange_NotAsScanned():
return notAsScanned(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( IdentityChange_Reset value)?  reset,TResult? Function( IdentityChange_KeyReplaced value)?  keyReplaced,TResult? Function( IdentityChange_OtherAccount value)?  otherAccount,TResult? Function( IdentityChange_NotAsScanned value)?  notAsScanned,}){
final _that = this;
switch (_that) {
case IdentityChange_Reset() when reset != null:
return reset(_that);case IdentityChange_KeyReplaced() when keyReplaced != null:
return keyReplaced(_that);case IdentityChange_OtherAccount() when otherAccount != null:
return otherAccount(_that);case IdentityChange_NotAsScanned() when notAsScanned != null:
return notAsScanned(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  reset,TResult Function()?  keyReplaced,TResult Function( bool rechecked)?  otherAccount,TResult Function()?  notAsScanned,required TResult orElse(),}) {final _that = this;
switch (_that) {
case IdentityChange_Reset() when reset != null:
return reset();case IdentityChange_KeyReplaced() when keyReplaced != null:
return keyReplaced();case IdentityChange_OtherAccount() when otherAccount != null:
return otherAccount(_that.rechecked);case IdentityChange_NotAsScanned() when notAsScanned != null:
return notAsScanned();case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  reset,required TResult Function()  keyReplaced,required TResult Function( bool rechecked)  otherAccount,required TResult Function()  notAsScanned,}) {final _that = this;
switch (_that) {
case IdentityChange_Reset():
return reset();case IdentityChange_KeyReplaced():
return keyReplaced();case IdentityChange_OtherAccount():
return otherAccount(_that.rechecked);case IdentityChange_NotAsScanned():
return notAsScanned();}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  reset,TResult? Function()?  keyReplaced,TResult? Function( bool rechecked)?  otherAccount,TResult? Function()?  notAsScanned,}) {final _that = this;
switch (_that) {
case IdentityChange_Reset() when reset != null:
return reset();case IdentityChange_KeyReplaced() when keyReplaced != null:
return keyReplaced();case IdentityChange_OtherAccount() when otherAccount != null:
return otherAccount(_that.rechecked);case IdentityChange_NotAsScanned() when notAsScanned != null:
return notAsScanned();case _:
  return null;

}
}

}

/// @nodoc


class IdentityChange_Reset extends IdentityChange {
  const IdentityChange_Reset(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is IdentityChange_Reset);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'IdentityChange.reset()';
}


}




/// @nodoc


class IdentityChange_KeyReplaced extends IdentityChange {
  const IdentityChange_KeyReplaced(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is IdentityChange_KeyReplaced);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'IdentityChange.keyReplaced()';
}


}




/// @nodoc


class IdentityChange_OtherAccount extends IdentityChange {
  const IdentityChange_OtherAccount({required this.rechecked}): super._();
  

/// This phone could check that other account again just now. When it
/// could not, the app adds that the contact may have replaced the
/// key there, which would not show here.
 final  bool rechecked;

/// Create a copy of IdentityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$IdentityChange_OtherAccountCopyWith<IdentityChange_OtherAccount> get copyWith => _$IdentityChange_OtherAccountCopyWithImpl<IdentityChange_OtherAccount>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is IdentityChange_OtherAccount&&(identical(other.rechecked, rechecked) || other.rechecked == rechecked));
}


@override
int get hashCode {
    return Object.hash(runtimeType,rechecked);
}

@override
String toString() {
    return 'IdentityChange.otherAccount(rechecked: $rechecked)';
}


}

/// @nodoc
abstract mixin class $IdentityChange_OtherAccountCopyWith<$Res> implements $IdentityChangeCopyWith<$Res> {
  factory $IdentityChange_OtherAccountCopyWith(IdentityChange_OtherAccount value, $Res Function(IdentityChange_OtherAccount) _then) = _$IdentityChange_OtherAccountCopyWithImpl;
@useResult
$Res call({
 bool rechecked
});




}
/// @nodoc
class _$IdentityChange_OtherAccountCopyWithImpl<$Res>
    implements $IdentityChange_OtherAccountCopyWith<$Res> {
  _$IdentityChange_OtherAccountCopyWithImpl(this._self, this._then);

  final IdentityChange_OtherAccount _self;
  final $Res Function(IdentityChange_OtherAccount) _then;

/// Create a copy of IdentityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rechecked = null,}) {
  return _then(IdentityChange_OtherAccount(
rechecked: null == rechecked ? _self.rechecked : rechecked // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class IdentityChange_NotAsScanned extends IdentityChange {
  const IdentityChange_NotAsScanned(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is IdentityChange_NotAsScanned);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'IdentityChange.notAsScanned()';
}


}




/// @nodoc
mixin _$VerificationState {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is VerificationState);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'VerificationState()';
}


}

/// @nodoc
class $VerificationStateCopyWith<$Res>  {
$VerificationStateCopyWith(VerificationState _, $Res Function(VerificationState) __);
}


/// Adds pattern-matching-related methods to [VerificationState].
extension VerificationStatePatterns on VerificationState {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( VerificationState_Waiting value)?  waiting,TResult Function( VerificationState_Compare value)?  compare,TResult Function( VerificationState_WaitingForOther value)?  waitingForOther,TResult Function( VerificationState_Done value)?  done,TResult Function( VerificationState_Ended value)?  ended,required TResult orElse(),}){
final _that = this;
switch (_that) {
case VerificationState_Waiting() when waiting != null:
return waiting(_that);case VerificationState_Compare() when compare != null:
return compare(_that);case VerificationState_WaitingForOther() when waitingForOther != null:
return waitingForOther(_that);case VerificationState_Done() when done != null:
return done(_that);case VerificationState_Ended() when ended != null:
return ended(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( VerificationState_Waiting value)  waiting,required TResult Function( VerificationState_Compare value)  compare,required TResult Function( VerificationState_WaitingForOther value)  waitingForOther,required TResult Function( VerificationState_Done value)  done,required TResult Function( VerificationState_Ended value)  ended,}){
final _that = this;
switch (_that) {
case VerificationState_Waiting():
return waiting(_that);case VerificationState_Compare():
return compare(_that);case VerificationState_WaitingForOther():
return waitingForOther(_that);case VerificationState_Done():
return done(_that);case VerificationState_Ended():
return ended(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( VerificationState_Waiting value)?  waiting,TResult? Function( VerificationState_Compare value)?  compare,TResult? Function( VerificationState_WaitingForOther value)?  waitingForOther,TResult? Function( VerificationState_Done value)?  done,TResult? Function( VerificationState_Ended value)?  ended,}){
final _that = this;
switch (_that) {
case VerificationState_Waiting() when waiting != null:
return waiting(_that);case VerificationState_Compare() when compare != null:
return compare(_that);case VerificationState_WaitingForOther() when waitingForOther != null:
return waitingForOther(_that);case VerificationState_Done() when done != null:
return done(_that);case VerificationState_Ended() when ended != null:
return ended(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  waiting,TResult Function( List<VerificationEmoji> emoji)?  compare,TResult Function()?  waitingForOther,TResult Function()?  done,TResult Function( bool differed)?  ended,required TResult orElse(),}) {final _that = this;
switch (_that) {
case VerificationState_Waiting() when waiting != null:
return waiting();case VerificationState_Compare() when compare != null:
return compare(_that.emoji);case VerificationState_WaitingForOther() when waitingForOther != null:
return waitingForOther();case VerificationState_Done() when done != null:
return done();case VerificationState_Ended() when ended != null:
return ended(_that.differed);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  waiting,required TResult Function( List<VerificationEmoji> emoji)  compare,required TResult Function()  waitingForOther,required TResult Function()  done,required TResult Function( bool differed)  ended,}) {final _that = this;
switch (_that) {
case VerificationState_Waiting():
return waiting();case VerificationState_Compare():
return compare(_that.emoji);case VerificationState_WaitingForOther():
return waitingForOther();case VerificationState_Done():
return done();case VerificationState_Ended():
return ended(_that.differed);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  waiting,TResult? Function( List<VerificationEmoji> emoji)?  compare,TResult? Function()?  waitingForOther,TResult? Function()?  done,TResult? Function( bool differed)?  ended,}) {final _that = this;
switch (_that) {
case VerificationState_Waiting() when waiting != null:
return waiting();case VerificationState_Compare() when compare != null:
return compare(_that.emoji);case VerificationState_WaitingForOther() when waitingForOther != null:
return waitingForOther();case VerificationState_Done() when done != null:
return done();case VerificationState_Ended() when ended != null:
return ended(_that.differed);case _:
  return null;

}
}

}

/// @nodoc


class VerificationState_Waiting extends VerificationState {
  const VerificationState_Waiting(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is VerificationState_Waiting);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'VerificationState.waiting()';
}


}




/// @nodoc


class VerificationState_Compare extends VerificationState {
  const VerificationState_Compare({required  List<VerificationEmoji> emoji}): _emoji = emoji,super._();
  

/// The emoji.
 final  List<VerificationEmoji> _emoji;
/// The emoji.
 List<VerificationEmoji> get emoji {
  if (_emoji is EqualUnmodifiableListView) return _emoji;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_emoji);
}


/// Create a copy of VerificationState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$VerificationState_CompareCopyWith<VerificationState_Compare> get copyWith => _$VerificationState_CompareCopyWithImpl<VerificationState_Compare>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is VerificationState_Compare&&const DeepCollectionEquality().equals(other.emoji, _emoji));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_emoji));
}

@override
String toString() {
    return 'VerificationState.compare(emoji: $emoji)';
}


}

/// @nodoc
abstract mixin class $VerificationState_CompareCopyWith<$Res> implements $VerificationStateCopyWith<$Res> {
  factory $VerificationState_CompareCopyWith(VerificationState_Compare value, $Res Function(VerificationState_Compare) _then) = _$VerificationState_CompareCopyWithImpl;
@useResult
$Res call({
 List<VerificationEmoji> emoji
});




}
/// @nodoc
class _$VerificationState_CompareCopyWithImpl<$Res>
    implements $VerificationState_CompareCopyWith<$Res> {
  _$VerificationState_CompareCopyWithImpl(this._self, this._then);

  final VerificationState_Compare _self;
  final $Res Function(VerificationState_Compare) _then;

/// Create a copy of VerificationState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? emoji = null,}) {
  return _then(VerificationState_Compare(
emoji: null == emoji ? _self._emoji : emoji // ignore: cast_nullable_to_non_nullable
as List<VerificationEmoji>,
  ));
}


}

/// @nodoc


class VerificationState_WaitingForOther extends VerificationState {
  const VerificationState_WaitingForOther(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is VerificationState_WaitingForOther);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'VerificationState.waitingForOther()';
}


}




/// @nodoc


class VerificationState_Done extends VerificationState {
  const VerificationState_Done(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is VerificationState_Done);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'VerificationState.done()';
}


}




/// @nodoc


class VerificationState_Ended extends VerificationState {
  const VerificationState_Ended({required this.differed}): super._();
  

/// The user said on one of the phones that the emoji differ, or the
/// keys that came are not those that the emoji stand for. The app
/// warns: somebody may be in between.
 final  bool differed;

/// Create a copy of VerificationState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$VerificationState_EndedCopyWith<VerificationState_Ended> get copyWith => _$VerificationState_EndedCopyWithImpl<VerificationState_Ended>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is VerificationState_Ended&&(identical(other.differed, differed) || other.differed == differed));
}


@override
int get hashCode {
    return Object.hash(runtimeType,differed);
}

@override
String toString() {
    return 'VerificationState.ended(differed: $differed)';
}


}

/// @nodoc
abstract mixin class $VerificationState_EndedCopyWith<$Res> implements $VerificationStateCopyWith<$Res> {
  factory $VerificationState_EndedCopyWith(VerificationState_Ended value, $Res Function(VerificationState_Ended) _then) = _$VerificationState_EndedCopyWithImpl;
@useResult
$Res call({
 bool differed
});




}
/// @nodoc
class _$VerificationState_EndedCopyWithImpl<$Res>
    implements $VerificationState_EndedCopyWith<$Res> {
  _$VerificationState_EndedCopyWithImpl(this._self, this._then);

  final VerificationState_Ended _self;
  final $Res Function(VerificationState_Ended) _then;

/// Create a copy of VerificationState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? differed = null,}) {
  return _then(VerificationState_Ended(
differed: null == differed ? _self.differed : differed // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

// dart format on
