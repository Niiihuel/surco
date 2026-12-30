# Builds the engine. Cargo knows by itself what changed.
if(ANDROID)
    # The C in the engine's crates is compiled by the NDK too.
    string(REPLACE "arm64-v8a" "aarch64" musicArchitecture "${ANDROID_ABI}")
    set(MUSIC_ENGINE_TARGET ${musicArchitecture}-linux-android)
    set(musicCompiler ${MUSIC_ENGINE_TARGET})
    if(ANDROID_ABI STREQUAL "armeabi-v7a")
        set(MUSIC_ENGINE_TARGET armv7-linux-androideabi)
        set(musicCompiler armv7a-linux-androideabi)
    endif()
    set(musicTools "${ANDROID_TOOLCHAIN_ROOT}/bin")
    string(REPLACE "-" "_" musicSuffix ${MUSIC_ENGINE_TARGET})
    string(TOUPPER "${musicSuffix}" musicLinker)
    set(musicAndroidEnv
        "CC_${musicSuffix}=${musicTools}/${musicCompiler}${ANDROID_PLATFORM_LEVEL}-clang"
        "CXX_${musicSuffix}=${musicTools}/${musicCompiler}${ANDROID_PLATFORM_LEVEL}-clang++"
        "CARGO_TARGET_${musicLinker}_LINKER=${musicTools}/${musicCompiler}${ANDROID_PLATFORM_LEVEL}-clang"
        "AR_${musicSuffix}=${musicTools}/llvm-ar"
        "ANDROID_PLATFORM=android-${ANDROID_PLATFORM_LEVEL}"
        "ANDROID_STL=${ANDROID_STL}")
    if(DEFINED ANDROID_NDK)
        list(APPEND musicAndroidEnv "ANDROID_NDK_HOME=${ANDROID_NDK}")
    endif()
    set(MUSIC_ENGINE_CARGO ${CMAKE_COMMAND} -E env ${musicAndroidEnv} cargo)
elseif(CMAKE_SYSTEM_NAME STREQUAL "iOS")
    set(MUSIC_ENGINE_TARGET aarch64-apple-ios)
    if(CMAKE_OSX_SYSROOT MATCHES "[Ss]imulator")
        set(MUSIC_ENGINE_TARGET aarch64-apple-ios-sim)
    endif()
    set(MUSIC_ENGINE_CARGO ${CMAKE_COMMAND} -E env "IPHONEOS_DEPLOYMENT_TARGET=${CMAKE_OSX_DEPLOYMENT_TARGET}" cargo)
elseif(APPLE AND CMAKE_OSX_DEPLOYMENT_TARGET)
    # The C in the engine's crates would be for the macOS that builds it.
    set(MUSIC_ENGINE_CARGO ${CMAKE_COMMAND} -E env "MACOSX_DEPLOYMENT_TARGET=${CMAKE_OSX_DEPLOYMENT_TARGET}" cargo)
endif()
set(MUSIC_ENGINE_TARGET "" CACHE STRING "Rust target of the engine; the host's when empty")
set(MUSIC_ENGINE_CARGO cargo CACHE STRING "Cargo, with what goes before its arguments")
set(musicEngineDirectory "${CMAKE_CURRENT_BINARY_DIR}/Engine")
set(musicEngineArguments build --release --lib --target-dir "${musicEngineDirectory}")
if(MUSIC_ENGINE_TARGET)
    list(APPEND musicEngineArguments --target ${MUSIC_ENGINE_TARGET})
endif()
set(musicEngineLibrary "${musicEngineDirectory}/${MUSIC_ENGINE_TARGET}/release/${CMAKE_STATIC_LIBRARY_PREFIX}music_engine${CMAKE_STATIC_LIBRARY_SUFFIX}")
add_custom_target(MusicEngineBuild
    COMMAND ${MUSIC_ENGINE_CARGO} ${musicEngineArguments}
    WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}/Engine"
    BYPRODUCTS "${musicEngineLibrary}"
    USES_TERMINAL VERBATIM)
add_dependencies(MusicEngine MusicEngineBuild)
target_link_libraries(MusicEngine INTERFACE "${musicEngineLibrary}")
if(WIN32)
    target_link_libraries(MusicEngine INTERFACE ws2_32 crypt32 bcrypt ntdll userenv advapi32 secur32 ncrypt ole32 avrt)
elseif(APPLE)
    target_link_libraries(MusicEngine INTERFACE "-framework Security" "-framework CoreFoundation" "-framework SystemConfiguration" "-framework AudioToolbox" iconv)
    if(CMAKE_SYSTEM_NAME STREQUAL "iOS")
        target_link_libraries(MusicEngine INTERFACE "-framework AVFoundation" "-framework MediaPlayer")
    else()
        target_link_libraries(MusicEngine INTERFACE "-framework CoreAudio" "-framework IOKit")
    endif()
elseif(ANDROID)
    target_link_libraries(MusicEngine INTERFACE aaudio log)
else()
    target_link_libraries(MusicEngine INTERFACE asound)
endif()
