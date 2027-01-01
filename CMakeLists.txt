cmake_minimum_required(VERSION 3.22)
project(Music VERSION 0.0.5 LANGUAGES CXX)

# Morphglass from GitHub, or from a checkout of it to try a change.
set(MUSIC_MORPHGLASS "" CACHE PATH "Checkout of Morphglass, in place of GitHub's")
if(APPLE)
    enable_language(OBJCXX)
    if(CMAKE_SYSTEM_NAME STREQUAL "iOS")
        set(MORPHGLASS_BUILD_UIKIT ON)
    endif()
elseif(NOT ANDROID)
    set(MORPHGLASS_BUILD_SDL ON)
    # The videos behind the songs. The other platforms have a player of their own.
    set(MORPHGLASS_BUILD_FFMPEG ON)
endif()
if(WIN32)
    # The C library keeps M_PI to itself otherwise, and names min and max as macros.
    add_compile_definitions(_USE_MATH_DEFINES NOMINMAX _CRT_SECURE_NO_WARNINGS)
endif()
set(MORPHGLASS_BUILD_TESTS OFF)
set(MORPHGLASS_SYMBOL_SCAN_DIRS "${CMAKE_CURRENT_SOURCE_DIR}/Source")
if(MUSIC_MORPHGLASS)
    add_subdirectory("${MUSIC_MORPHGLASS}" "${CMAKE_CURRENT_BINARY_DIR}/_deps/morphglass-build" EXCLUDE_FROM_ALL)
else()
    include(FetchContent)
    # The one that this was tried with, so that a version is always built from the same.
    file(STRINGS cmake/Morphglass.commit musicCommit)
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS cmake/Morphglass.commit)
    # A folder that was built with another one would keep its engine and its paths.
    if(NOT musicCommit STREQUAL "${MUSIC_MORPHGLASS_COMMIT}")
        file(REMOVE_RECURSE "${CMAKE_CURRENT_BINARY_DIR}/_deps/morphglass-src/External")
        foreach(kept MORPHGLASS_LIGHTMORPH_SOURCE_DIR MORPHGLASS_LIGHTMORPH_GIT_TAG MORPHGLASS_SYSTEM_SYMBOLS_DIR
                accesskit_DIR _accesskit_static_lib)
            unset(${kept} CACHE)
        endforeach()
        set(MUSIC_MORPHGLASS_COMMIT "${musicCommit}" CACHE INTERNAL "The one that this folder was built with")
    endif()
    FetchContent_Declare(morphglass GIT_REPOSITORY https://github.com/Niiihuel/Morphglass.git GIT_TAG ${musicCommit})
    FetchContent_MakeAvailable(morphglass)
    set(MUSIC_MORPHGLASS "${morphglass_SOURCE_DIR}")
endif()

# The engine, in Rust. The demo has another one in its place and does without it.
option(MUSIC_DEMO "Use the engine that makes everything up" OFF)
add_library(MusicEngine INTERFACE)
target_include_directories(MusicEngine INTERFACE Engine/include)
if(NOT MUSIC_DEMO)
    include(cmake/Engine.cmake)
endif()

# The symbols that Morphglass lacks (Resources/symbols.py), in the program itself.
find_package(Python3 REQUIRED COMPONENTS Interpreter)
set(musicResources "${CMAKE_CURRENT_BINARY_DIR}/MusicResources.cpp")
file(GLOB musicSymbols CONFIGURE_DEPENDS Resources/Symbols/*.json)
file(GLOB musicPictures CONFIGURE_DEPENDS Resources/System/*)
add_custom_command(OUTPUT "${musicResources}"
    COMMAND "${Python3_EXECUTABLE}" "${MUSIC_MORPHGLASS}/script/resources/build_resources.py"
        "${CMAKE_CURRENT_SOURCE_DIR}/Resources/System.json" --symbols "${CMAKE_CURRENT_SOURCE_DIR}/Resources/Symbols"
        --symbol musicResourceArchive --embed "${musicResources}"
    DEPENDS Resources/System.json ${musicPictures} ${musicSymbols}
    VERBATIM)

add_library(MusicApp OBJECT
    Source/DevicesController.cpp
    Source/Engine.cpp
    Source/Artwork.cpp
    Source/Portrait.cpp
    Source/Cells.cpp
    Source/News.cpp
    Source/Notice.cpp
    Source/Offer.cpp
    Source/Actions.cpp
    Source/Cropper.cpp
    Source/PlaylistEditor.cpp
    Source/Record.cpp
    Source/Services.cpp
    Source/Settings.cpp
    Source/Sidebar.cpp
    Source/SignInController.cpp
    Source/Updates.cpp
    Source/Welcome.cpp
    Source/LyricsView.cpp
    Source/PageController.cpp
    Source/PlayerController.cpp
    Source/PlayerTransition.cpp
    Source/Transport.cpp
    Source/Words.cpp
    Source/App.cpp
    "${musicResources}")
target_include_directories(MusicApp PUBLIC Source)
target_link_libraries(MusicApp PUBLIC Morphglass::Morphglass MusicEngine)
target_compile_definitions(MusicApp PRIVATE MUSIC_VERSION="${PROJECT_VERSION}")
set_target_properties(MusicApp PROPERTIES CXX_EXTENSIONS OFF POSITION_INDEPENDENT_CODE ON)
if(MORPHGLASS_BUILD_FFMPEG)
    # shortcut: the app does not open where FFmpeg has another major version than the one it was built with; when it
    # is packaged for more than one distribution, build a small one into it.
    target_link_libraries(MusicApp PUBLIC Morphglass::FFmpeg)
endif()

set(musicDemo $<$<BOOL:${MUSIC_DEMO}>:${CMAKE_CURRENT_SOURCE_DIR}/Tests/DemoEngine.cpp>)

if(APPLE)
    set(musicIdentifier io.github.niiihuel.surco)
    if(CMAKE_SYSTEM_NAME STREQUAL "iOS")
        # Apple never gives again the one of an app that was removed, which was that of the Surco before this one.
        set(musicIdentifier io.github.niiihuel.surco.music)
        set(MUSIC_BUILD 1 CACHE STRING "Which build of this version it is, for TestFlight")
        add_executable(Music MACOSX_BUNDLE Platform/iOS/main.mm Platform/iOS/Sound.mm
            Platform/iOS/SignIn.mm Platform/iOS/Avatar.mm Platform/iOS/LocalFiles.mm ${musicDemo})
        target_link_libraries(Music PRIVATE MusicApp Morphglass::UIKit "-framework UIKit" "-framework AVFoundation"
            "-framework AVKit" "-framework MediaPlayer" "-framework WebKit" "-framework AuthenticationServices"
            "-framework PhotosUI" "-framework UniformTypeIdentifiers")
        set_target_properties(Music PROPERTIES
            MACOSX_BUNDLE_INFO_PLIST "${CMAKE_CURRENT_SOURCE_DIR}/Platform/iOS/Info.plist"
            XCODE_ATTRIBUTE_PRODUCT_BUNDLE_IDENTIFIER ${musicIdentifier}
            MACOSX_BUNDLE_BUNDLE_VERSION "${MUSIC_BUILD}"
            XCODE_ATTRIBUTE_ASSETCATALOG_COMPILER_APPICON_NAME AppIcon
            XCODE_ATTRIBUTE_TARGETED_DEVICE_FAMILY "1,2")
        set(musicPhoneResources Platform/iOS/PrivacyInfo.xcprivacy)
        # Only Xcode turns it into the icon and what the app opens with.
        if(CMAKE_GENERATOR STREQUAL "Xcode")
            list(APPEND musicPhoneResources Platform/iOS/Assets.xcassets)
        endif()
        target_sources(Music PRIVATE ${musicPhoneResources})
        set_source_files_properties(${musicPhoneResources} PROPERTIES MACOSX_PACKAGE_LOCATION Resources)
    else()
        add_executable(Music MACOSX_BUNDLE Platform/macOS/main.mm Platform/macOS/Surco.icns ${musicDemo})
        set_source_files_properties(Platform/macOS/Surco.icns PROPERTIES MACOSX_PACKAGE_LOCATION Resources)
        set_target_properties(Music PROPERTIES MACOSX_BUNDLE_ICON_FILE Surco)
        target_link_libraries(Music PRIVATE MusicApp Morphglass::AppKit "-framework AppKit"
            "-framework UniformTypeIdentifiers")
    endif()
    set_target_properties(Music PROPERTIES OBJCXX_STANDARD 20 MACOSX_BUNDLE_GUI_IDENTIFIER ${musicIdentifier}
        OUTPUT_NAME Surco MACOSX_BUNDLE_BUNDLE_NAME Surco MACOSX_BUNDLE_SHORT_VERSION_STRING ${PROJECT_VERSION})
    # For every language: with one of them named, Xcode does not get it.
    target_compile_options(Music PRIVATE -fobjc-arc)
    morphglass_add_system_resources(Music)
    # What draws, which goes with the resources.
    get_directory_property(musicShaders DIRECTORY "${MUSIC_MORPHGLASS}" DEFINITION MORPHGLASS_SHADER_LIBRARY)
    add_dependencies(Music MorphglassShaders)
    target_sources(Music PRIVATE "${musicShaders}")
    set_source_files_properties("${musicShaders}" PROPERTIES GENERATED TRUE MACOSX_PACKAGE_LOCATION Resources)
elseif(NOT ANDROID)
    find_package(SDL3 REQUIRED CONFIG)
    add_executable(Music Platform/Desktop/main.cpp)
    target_link_libraries(Music PRIVATE MusicApp Morphglass::SDL SDL3::SDL3)
    set_target_properties(Music PROPERTIES OUTPUT_NAME surco)
    morphglass_add_system_resources(Music)
    if(WIN32)
        enable_language(RC)
        target_sources(Music PRIVATE Platform/Windows/Surco.rc Platform/Windows/Surco.manifest)
        # Without the window of a console.
        set_target_properties(Music PROPERTIES WIN32_EXECUTABLE ON)
    endif()

    # The interface with an engine that makes everything up: no network, account or sound.
    add_executable(MusicDemo EXCLUDE_FROM_ALL Platform/Desktop/main.cpp Tests/DemoEngine.cpp)
    target_link_libraries(MusicDemo PRIVATE MusicApp Morphglass::SDL SDL3::SDL3)
    morphglass_add_system_resources(MusicDemo)
    if(WIN32)
        foreach(program Music MusicDemo)
            target_sources(${program} PRIVATE Platform/Windows/TitleBar.cpp)
            target_include_directories(${program} PRIVATE Platform/Windows)
            target_link_libraries(${program} PRIVATE comctl32 dwmapi shell32)
        endforeach()
    endif()

    enable_testing()
    add_executable(MusicTests EXCLUDE_FROM_ALL Tests/ArtworkTests.cpp Tests/EngineTests.cpp Tests/DemoEngine.cpp)
    target_link_libraries(MusicTests PRIVATE MusicApp Morphglass::SDL SDL3::SDL3)
    add_test(NAME MusicTests COMMAND MusicTests)
endif()

if(ANDROID)
    add_library(MusicAndroid SHARED Platform/Android/MusicAndroid.cpp ${musicDemo})
    target_include_directories(MusicAndroid PRIVATE "${MUSIC_MORPHGLASS}")
    target_link_libraries(MusicAndroid PRIVATE MusicApp Morphglass::Android)
    # The threads of the demo that stop on their own are still experimental in the NDK.
    target_compile_options(MusicAndroid PRIVATE $<$<BOOL:${MUSIC_DEMO}>:-fexperimental-library>)
    # Only what Java calls is seen from outside, and what is not used goes away. Android 15 has pages of 16 KB.
    target_link_options(MusicAndroid PRIVATE "-Wl,--exclude-libs,ALL" "-Wl,--gc-sections" "-Wl,-z,max-page-size=16384")
endif()
