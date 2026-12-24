# SPDX-License-Identifier: AGPL-3.0-only
#
# The core library on iOS, for the app and for its notification extension.
# Before compiling, cargokit builds core/usir-ffi as a static library for the
# architectures Xcode asks for (arm64 devices, arm64 simulators), and it goes
# into this pod's framework: the functions named in UsirCore.exports and all
# they need. The framework is in the app once, and the extension uses the same
# file. This pod must not depend on Flutter: the extension has no use for it,
# and little memory.
Pod::Spec.new do |s|
  s.name             = 'UsirCore'
  s.version          = '0.0.0'
  s.summary          = 'The U社 core library.'
  s.description      = 'Compiles core/usir-ffi with cargokit and links it statically.'
  s.homepage         = 'https://github.com/wmqfl861/usir'
  s.license          = { :type => 'AGPL-3.0-only' }
  s.author           = { 'U社' => 'wp9' }

  s.source           = { :path => '.' }
  s.source_files     = 'Core/**/*'
  s.resources        = 'PrivacyInfo.xcprivacy'
  s.platform         = :ios, '15.0'
  s.swift_version    = '5.0'

  # The system frameworks the static library links against. The ios job of
  # mobile-build prints the full list with
  # `cargo rustc -p usir-ffi --target aarch64-apple-ios -- --print native-static-libs`;
  # SQLCipher's CommonCrypto lives in Security.
  s.frameworks       = 'Security', 'SystemConfiguration', 'CoreFoundation'

  s.script_phase = {
    :name => 'Build Rust library',
    # The crate directory relative to this file, and the library name.
    :script => 'sh "$PODS_TARGET_SRCROOT/../cargokit/build_pod.sh" ../../../core/usir-ffi usir_ffi',
    :execution_position => :before_compile,
    :input_files => ['${BUILT_PRODUCTS_DIR}/cargokit_phony'],
    # Tells Xcode that the step creates the library that -force_load uses.
    :output_files => ["${BUILT_PRODUCTS_DIR}/libusir_ffi.a"],
  }
  s.pod_target_xcconfig = {
    'DEFINES_MODULE' => 'YES',
    # Apple silicon simulators only: no x86_64 simulator slice to build.
    'EXCLUDED_ARCHS[sdk=iphonesimulator*]' => 'i386 x86_64',
    # All of the static library is loaded, and then only what the listed
    # functions need stays.
    'OTHER_LDFLAGS' => '-force_load ${BUILT_PRODUCTS_DIR}/libusir_ffi.a',
    'EXPORTED_SYMBOLS_FILE' => '${PODS_TARGET_SRCROOT}/UsirCore.exports',
    'DEAD_CODE_STRIPPING' => 'YES',
  }
end
