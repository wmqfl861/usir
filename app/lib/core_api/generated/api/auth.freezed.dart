// SPDX-License-Identifier: AGPL-3.0-only

// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'auth.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$CodeAddress {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CodeAddress);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CodeAddress()';
}


}

/// @nodoc
class $CodeAddressCopyWith<$Res>  {
$CodeAddressCopyWith(CodeAddress _, $Res Function(CodeAddress) __);
}


/// Adds pattern-matching-related methods to [CodeAddress].
extension CodeAddressPatterns on CodeAddress {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( CodeAddress_Email value)?  email,TResult Function( CodeAddress_Phone value)?  phone,required TResult orElse(),}){
final _that = this;
switch (_that) {
case CodeAddress_Email() when email != null:
return email(_that);case CodeAddress_Phone() when phone != null:
return phone(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( CodeAddress_Email value)  email,required TResult Function( CodeAddress_Phone value)  phone,}){
final _that = this;
switch (_that) {
case CodeAddress_Email():
return email(_that);case CodeAddress_Phone():
return phone(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( CodeAddress_Email value)?  email,TResult? Function( CodeAddress_Phone value)?  phone,}){
final _that = this;
switch (_that) {
case CodeAddress_Email() when email != null:
return email(_that);case CodeAddress_Phone() when phone != null:
return phone(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String address)?  email,TResult Function( String number)?  phone,required TResult orElse(),}) {final _that = this;
switch (_that) {
case CodeAddress_Email() when email != null:
return email(_that.address);case CodeAddress_Phone() when phone != null:
return phone(_that.number);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String address)  email,required TResult Function( String number)  phone,}) {final _that = this;
switch (_that) {
case CodeAddress_Email():
return email(_that.address);case CodeAddress_Phone():
return phone(_that.number);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String address)?  email,TResult? Function( String number)?  phone,}) {final _that = this;
switch (_that) {
case CodeAddress_Email() when email != null:
return email(_that.address);case CodeAddress_Phone() when phone != null:
return phone(_that.number);case _:
  return null;

}
}

}

/// @nodoc


class CodeAddress_Email extends CodeAddress {
  const CodeAddress_Email({required this.address}): super._();
  

/// The address as the user typed it.
 final  String address;

/// Create a copy of CodeAddress
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CodeAddress_EmailCopyWith<CodeAddress_Email> get copyWith => _$CodeAddress_EmailCopyWithImpl<CodeAddress_Email>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CodeAddress_Email&&(identical(other.address, address) || other.address == address));
}


@override
int get hashCode {
    return Object.hash(runtimeType,address);
}

@override
String toString() {
    return 'CodeAddress.email(address: $address)';
}


}

/// @nodoc
abstract mixin class $CodeAddress_EmailCopyWith<$Res> implements $CodeAddressCopyWith<$Res> {
  factory $CodeAddress_EmailCopyWith(CodeAddress_Email value, $Res Function(CodeAddress_Email) _then) = _$CodeAddress_EmailCopyWithImpl;
@useResult
$Res call({
 String address
});




}
/// @nodoc
class _$CodeAddress_EmailCopyWithImpl<$Res>
    implements $CodeAddress_EmailCopyWith<$Res> {
  _$CodeAddress_EmailCopyWithImpl(this._self, this._then);

  final CodeAddress_Email _self;
  final $Res Function(CodeAddress_Email) _then;

/// Create a copy of CodeAddress
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? address = null,}) {
  return _then(CodeAddress_Email(
address: null == address ? _self.address : address // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CodeAddress_Phone extends CodeAddress {
  const CodeAddress_Phone({required this.number}): super._();
  

/// The number with its country code, such as `+8613800138000`.
/// Spaces, hyphens and brackets do not matter.
 final  String number;

/// Create a copy of CodeAddress
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CodeAddress_PhoneCopyWith<CodeAddress_Phone> get copyWith => _$CodeAddress_PhoneCopyWithImpl<CodeAddress_Phone>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CodeAddress_Phone&&(identical(other.number, number) || other.number == number));
}


@override
int get hashCode {
    return Object.hash(runtimeType,number);
}

@override
String toString() {
    return 'CodeAddress.phone(number: $number)';
}


}

/// @nodoc
abstract mixin class $CodeAddress_PhoneCopyWith<$Res> implements $CodeAddressCopyWith<$Res> {
  factory $CodeAddress_PhoneCopyWith(CodeAddress_Phone value, $Res Function(CodeAddress_Phone) _then) = _$CodeAddress_PhoneCopyWithImpl;
@useResult
$Res call({
 String number
});




}
/// @nodoc
class _$CodeAddress_PhoneCopyWithImpl<$Res>
    implements $CodeAddress_PhoneCopyWith<$Res> {
  _$CodeAddress_PhoneCopyWithImpl(this._self, this._then);

  final CodeAddress_Phone _self;
  final $Res Function(CodeAddress_Phone) _then;

/// Create a copy of CodeAddress
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? number = null,}) {
  return _then(CodeAddress_Phone(
number: null == number ? _self.number : number // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$LoginIdentity {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LoginIdentity);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'LoginIdentity()';
}


}

/// @nodoc
class $LoginIdentityCopyWith<$Res>  {
$LoginIdentityCopyWith(LoginIdentity _, $Res Function(LoginIdentity) __);
}


/// Adds pattern-matching-related methods to [LoginIdentity].
extension LoginIdentityPatterns on LoginIdentity {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( LoginIdentity_Email value)?  email,TResult Function( LoginIdentity_Phone value)?  phone,TResult Function( LoginIdentity_Google value)?  google,TResult Function( LoginIdentity_Apple value)?  apple,TResult Function( LoginIdentity_Key value)?  key,required TResult orElse(),}){
final _that = this;
switch (_that) {
case LoginIdentity_Email() when email != null:
return email(_that);case LoginIdentity_Phone() when phone != null:
return phone(_that);case LoginIdentity_Google() when google != null:
return google(_that);case LoginIdentity_Apple() when apple != null:
return apple(_that);case LoginIdentity_Key() when key != null:
return key(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( LoginIdentity_Email value)  email,required TResult Function( LoginIdentity_Phone value)  phone,required TResult Function( LoginIdentity_Google value)  google,required TResult Function( LoginIdentity_Apple value)  apple,required TResult Function( LoginIdentity_Key value)  key,}){
final _that = this;
switch (_that) {
case LoginIdentity_Email():
return email(_that);case LoginIdentity_Phone():
return phone(_that);case LoginIdentity_Google():
return google(_that);case LoginIdentity_Apple():
return apple(_that);case LoginIdentity_Key():
return key(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( LoginIdentity_Email value)?  email,TResult? Function( LoginIdentity_Phone value)?  phone,TResult? Function( LoginIdentity_Google value)?  google,TResult? Function( LoginIdentity_Apple value)?  apple,TResult? Function( LoginIdentity_Key value)?  key,}){
final _that = this;
switch (_that) {
case LoginIdentity_Email() when email != null:
return email(_that);case LoginIdentity_Phone() when phone != null:
return phone(_that);case LoginIdentity_Google() when google != null:
return google(_that);case LoginIdentity_Apple() when apple != null:
return apple(_that);case LoginIdentity_Key() when key != null:
return key(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String address)?  email,TResult Function( String number)?  phone,TResult Function( String? email)?  google,TResult Function( String? email)?  apple,TResult Function()?  key,required TResult orElse(),}) {final _that = this;
switch (_that) {
case LoginIdentity_Email() when email != null:
return email(_that.address);case LoginIdentity_Phone() when phone != null:
return phone(_that.number);case LoginIdentity_Google() when google != null:
return google(_that.email);case LoginIdentity_Apple() when apple != null:
return apple(_that.email);case LoginIdentity_Key() when key != null:
return key();case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String address)  email,required TResult Function( String number)  phone,required TResult Function( String? email)  google,required TResult Function( String? email)  apple,required TResult Function()  key,}) {final _that = this;
switch (_that) {
case LoginIdentity_Email():
return email(_that.address);case LoginIdentity_Phone():
return phone(_that.number);case LoginIdentity_Google():
return google(_that.email);case LoginIdentity_Apple():
return apple(_that.email);case LoginIdentity_Key():
return key();}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String address)?  email,TResult? Function( String number)?  phone,TResult? Function( String? email)?  google,TResult? Function( String? email)?  apple,TResult? Function()?  key,}) {final _that = this;
switch (_that) {
case LoginIdentity_Email() when email != null:
return email(_that.address);case LoginIdentity_Phone() when phone != null:
return phone(_that.number);case LoginIdentity_Google() when google != null:
return google(_that.email);case LoginIdentity_Apple() when apple != null:
return apple(_that.email);case LoginIdentity_Key() when key != null:
return key();case _:
  return null;

}
}

}

/// @nodoc


class LoginIdentity_Email extends LoginIdentity {
  const LoginIdentity_Email({required this.address}): super._();
  

/// The address.
 final  String address;

/// Create a copy of LoginIdentity
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LoginIdentity_EmailCopyWith<LoginIdentity_Email> get copyWith => _$LoginIdentity_EmailCopyWithImpl<LoginIdentity_Email>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LoginIdentity_Email&&(identical(other.address, address) || other.address == address));
}


@override
int get hashCode {
    return Object.hash(runtimeType,address);
}

@override
String toString() {
    return 'LoginIdentity.email(address: $address)';
}


}

/// @nodoc
abstract mixin class $LoginIdentity_EmailCopyWith<$Res> implements $LoginIdentityCopyWith<$Res> {
  factory $LoginIdentity_EmailCopyWith(LoginIdentity_Email value, $Res Function(LoginIdentity_Email) _then) = _$LoginIdentity_EmailCopyWithImpl;
@useResult
$Res call({
 String address
});




}
/// @nodoc
class _$LoginIdentity_EmailCopyWithImpl<$Res>
    implements $LoginIdentity_EmailCopyWith<$Res> {
  _$LoginIdentity_EmailCopyWithImpl(this._self, this._then);

  final LoginIdentity_Email _self;
  final $Res Function(LoginIdentity_Email) _then;

/// Create a copy of LoginIdentity
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? address = null,}) {
  return _then(LoginIdentity_Email(
address: null == address ? _self.address : address // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class LoginIdentity_Phone extends LoginIdentity {
  const LoginIdentity_Phone({required this.number}): super._();
  

/// The number with its country code, such as `+8613800138000`.
 final  String number;

/// Create a copy of LoginIdentity
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LoginIdentity_PhoneCopyWith<LoginIdentity_Phone> get copyWith => _$LoginIdentity_PhoneCopyWithImpl<LoginIdentity_Phone>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LoginIdentity_Phone&&(identical(other.number, number) || other.number == number));
}


@override
int get hashCode {
    return Object.hash(runtimeType,number);
}

@override
String toString() {
    return 'LoginIdentity.phone(number: $number)';
}


}

/// @nodoc
abstract mixin class $LoginIdentity_PhoneCopyWith<$Res> implements $LoginIdentityCopyWith<$Res> {
  factory $LoginIdentity_PhoneCopyWith(LoginIdentity_Phone value, $Res Function(LoginIdentity_Phone) _then) = _$LoginIdentity_PhoneCopyWithImpl;
@useResult
$Res call({
 String number
});




}
/// @nodoc
class _$LoginIdentity_PhoneCopyWithImpl<$Res>
    implements $LoginIdentity_PhoneCopyWith<$Res> {
  _$LoginIdentity_PhoneCopyWithImpl(this._self, this._then);

  final LoginIdentity_Phone _self;
  final $Res Function(LoginIdentity_Phone) _then;

/// Create a copy of LoginIdentity
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? number = null,}) {
  return _then(LoginIdentity_Phone(
number: null == number ? _self.number : number // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class LoginIdentity_Google extends LoginIdentity {
  const LoginIdentity_Google({this.email}): super._();
  

/// Its email address, if Google gave it.
 final  String? email;

/// Create a copy of LoginIdentity
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LoginIdentity_GoogleCopyWith<LoginIdentity_Google> get copyWith => _$LoginIdentity_GoogleCopyWithImpl<LoginIdentity_Google>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LoginIdentity_Google&&(identical(other.email, email) || other.email == email));
}


@override
int get hashCode {
    return Object.hash(runtimeType,email);
}

@override
String toString() {
    return 'LoginIdentity.google(email: $email)';
}


}

/// @nodoc
abstract mixin class $LoginIdentity_GoogleCopyWith<$Res> implements $LoginIdentityCopyWith<$Res> {
  factory $LoginIdentity_GoogleCopyWith(LoginIdentity_Google value, $Res Function(LoginIdentity_Google) _then) = _$LoginIdentity_GoogleCopyWithImpl;
@useResult
$Res call({
 String? email
});




}
/// @nodoc
class _$LoginIdentity_GoogleCopyWithImpl<$Res>
    implements $LoginIdentity_GoogleCopyWith<$Res> {
  _$LoginIdentity_GoogleCopyWithImpl(this._self, this._then);

  final LoginIdentity_Google _self;
  final $Res Function(LoginIdentity_Google) _then;

/// Create a copy of LoginIdentity
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? email = freezed,}) {
  return _then(LoginIdentity_Google(
email: freezed == email ? _self.email : email // ignore: cast_nullable_to_non_nullable
as String?,
  ));
}


}

/// @nodoc


class LoginIdentity_Apple extends LoginIdentity {
  const LoginIdentity_Apple({this.email}): super._();
  

/// The email address that Apple gave, if any: it can be one that
/// Apple made up for this app.
 final  String? email;

/// Create a copy of LoginIdentity
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LoginIdentity_AppleCopyWith<LoginIdentity_Apple> get copyWith => _$LoginIdentity_AppleCopyWithImpl<LoginIdentity_Apple>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LoginIdentity_Apple&&(identical(other.email, email) || other.email == email));
}


@override
int get hashCode {
    return Object.hash(runtimeType,email);
}

@override
String toString() {
    return 'LoginIdentity.apple(email: $email)';
}


}

/// @nodoc
abstract mixin class $LoginIdentity_AppleCopyWith<$Res> implements $LoginIdentityCopyWith<$Res> {
  factory $LoginIdentity_AppleCopyWith(LoginIdentity_Apple value, $Res Function(LoginIdentity_Apple) _then) = _$LoginIdentity_AppleCopyWithImpl;
@useResult
$Res call({
 String? email
});




}
/// @nodoc
class _$LoginIdentity_AppleCopyWithImpl<$Res>
    implements $LoginIdentity_AppleCopyWith<$Res> {
  _$LoginIdentity_AppleCopyWithImpl(this._self, this._then);

  final LoginIdentity_Apple _self;
  final $Res Function(LoginIdentity_Apple) _then;

/// Create a copy of LoginIdentity
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? email = freezed,}) {
  return _then(LoginIdentity_Apple(
email: freezed == email ? _self.email : email // ignore: cast_nullable_to_non_nullable
as String?,
  ));
}


}

/// @nodoc


class LoginIdentity_Key extends LoginIdentity {
  const LoginIdentity_Key(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LoginIdentity_Key);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'LoginIdentity.key()';
}


}




// dart format on
